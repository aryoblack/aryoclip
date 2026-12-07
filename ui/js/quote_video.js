// AI Quote Video Studio Frontend Controller (Tauri Rust QuoteGeneratorService)
import { $, el, hooks, toast } from './core.js';

const qapi = () => window.aryoclip?.quote;

const QS = {
  tab: 'dashboard',
  activeProjectId: null,
  bundle: null,
  selectedItem: null,
  templates: [],
  assets: [],
  jobs: [],
  history: [],
  pollTimer: null,
};

function switchTab(tab) {
  QS.tab = tab;
  document.querySelectorAll('.qv-tab').forEach((b) => {
    const on = b.dataset.qvTab === tab;
    b.classList.toggle('on', on);
    b.classList.toggle('pri', on);
    b.classList.toggle('ghost', !on);
  });
  document.querySelectorAll('.qv-panel').forEach((p) => {
    p.classList.toggle('hidden', p.dataset.qvPanel !== tab);
  });
  if (tab === 'create') updateCreateLivePreview();
  if (tab === 'queue' || tab === 'dashboard' || tab === 'library') {
    refreshJobs();
  }
  if ((tab === 'editor' || tab === 'storyboard') && !QS.activeProjectId) {
    autoLoadLatestProject();
  }
  if (tab === 'history') refreshHistory();
}

let _activeVideoBlobUrl = null;
let _activeAudioBlobUrl = null;

async function mediaBlobUrl(path, mimeType, isAudio = false) {
  if (!path) return '';
  if (qapi()?.readMediaBytes) {
    const buf = await qapi().readMediaBytes(path);
    const bytes = buf instanceof ArrayBuffer ? new Uint8Array(buf) : new Uint8Array(buf);
    const url = URL.createObjectURL(new Blob([bytes], { type: mimeType }));
    if (isAudio) {
      if (_activeAudioBlobUrl) URL.revokeObjectURL(_activeAudioBlobUrl);
      _activeAudioBlobUrl = url;
    } else {
      if (_activeVideoBlobUrl) URL.revokeObjectURL(_activeVideoBlobUrl);
      _activeVideoBlobUrl = url;
    }
    return url;
  }
  return `file:///${path.replace(/\\/g, '/')}`;
}

export async function loadQuoteVideo() {
  if (!qapi()) {
    if ($('qv-active-badge')) $('qv-active-badge').textContent = 'Butuh Tauri Desktop Runtime';
    return;
  }
  await Promise.all([
    refreshDashboard(),
    refreshTemplates(),
    refreshAssets(),
    refreshVoiceProfiles(),
    refreshJobs(),
    refreshHistory(),
  ]);
}

async function refreshDashboard() {
  try {
    const d = await qapi().dashboard();
    const kpis = $('qv-kpis');
    if (kpis) {
      kpis.replaceChildren(
        kpiCard('Total Projects', d.total_projects),
        kpiCard('Video Selesai', d.total_rendered_videos),
        kpiCard('Antrean Aktif', d.active_jobs),
        kpiCard('Job Gagal', d.failed_jobs),
        kpiCard('Template', d.total_templates),
        kpiCard('Media Assets', d.total_assets),
      );
    }
    if ($('qv-active-badge')) {
      $('qv-active-badge').textContent = d.active_jobs > 0 ? `${d.active_jobs} render aktif` : 'Siap';
    }

    const projSel = $('qv-ed-proj-select');
    if (projSel) {
      const prev = QS.activeProjectId || projSel.value;
      projSel.replaceChildren();
      if (!d.recent_projects?.length) {
        projSel.append(el('option', { value: '' }, '— Belum ada project —'));
      } else {
        for (const p of d.recent_projects) {
          projSel.append(el('option', { value: p.id }, `${p.title} (${p.niche})`));
        }
        if (prev && d.recent_projects.some((p) => p.id === prev)) {
          projSel.value = prev;
        }
      }
    }

    if (!QS.activeProjectId && d.recent_projects?.length) {
      await loadProjectSilent(d.recent_projects[0].id);
    }

    const projBox = $('qv-dash-projects');
    if (projBox) {
      projBox.replaceChildren();
      if (!d.recent_projects?.length) {
        projBox.append(el('p', { class: 'hint' }, 'Belum ada project quote. Klik "+ Buat Quote Video" untuk mulai.'));
      } else {
        for (const p of d.recent_projects) {
          const openBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Buka');
          openBtn.onclick = () => openProject(p.id);
          const delBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Hapus');
          delBtn.onclick = async () => {
            if (!confirm(`Hapus project "${p.title}"?`)) return;
            try {
              await qapi().deleteProject(p.id);
              toast('Project dihapus');
              refreshDashboard();
            } catch (e) {
              toast(e?.message || String(e), true);
            }
          };
          projBox.append(
            el('div', { class: 'dash-item' }, [
              el('div', {}, [
                el('strong', {}, p.title),
                el('div', { class: 'hint' }, `${p.niche} · ${p.theme} · ${p.duration_s}s · ${p.video_ratio} · ${p.status}`),
              ]),
              el('div', { class: 'row' }, [openBtn, delBtn]),
            ]),
          );
        }
      }
    }

    const jobBox = $('qv-dash-jobs');
    if (jobBox) {
      jobBox.replaceChildren();
      if (!d.recent_jobs?.length) {
        jobBox.append(el('p', { class: 'hint' }, 'Belum ada render job.'));
      } else {
        for (const j of d.recent_jobs.slice(0, 6)) {
          jobBox.append(
            el('div', { class: 'dash-item' }, [
              el('div', {}, [
                el('strong', {}, `${j.status.toUpperCase()} (${Math.round(j.progress)}%)`),
                el('div', { class: 'hint' }, j.current_step || j.id),
              ]),
              el('span', { class: 'hint' }, j.batch_id ? 'Batch' : 'Single'),
            ]),
          );
        }
      }
    }
  } catch (e) {
    toast(`Gagal memuat dashboard: ${e}`, true);
  }
}

function kpiCard(label, value) {
  return el('div', { class: 'stat-card' }, [
    el('div', { class: 'stat-val' }, String(value ?? 0)),
    el('div', { class: 'stat-lbl' }, label),
  ]);
}

function collectInput() {
  const durSel = $('qv-dur')?.value || '30';
  const duration_s = durSel === 'custom' ? Math.max(5, Math.min(300, Number($('qv-dur-custom')?.value || 30))) : Number(durSel);
  const qtySel = $('qv-qty')?.value || '1';
  const quantity = qtySel === 'custom' ? Math.max(1, Math.min(25, Number($('qv-qty-custom')?.value || 1))) : Number(qtySel);
  const keywords = ($('qv-keywords')?.value || '')
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);

  return {
    title: $('qv-title')?.value?.trim() || null,
    niche: $('qv-niche')?.value || 'Motivasi',
    custom_niche: $('qv-custom-niche')?.value?.trim() || null,
    theme: $('qv-theme')?.value || 'Inspirational',
    custom_theme: $('qv-custom-theme')?.value?.trim() || null,
    language: $('qv-lang')?.value || 'Indonesia',
    duration_s,
    video_ratio: $('qv-ratio')?.value || '9:16',
    visual_style: $('qv-visual-style')?.value || 'Cinematic',
    voice_preset: $('qv-voice-preset')?.value || 'Male',
    voice_speed: Number($('qv-voice-speed')?.value || 1.0),
    voice_pitch: Number($('qv-voice-pitch')?.value || 0),
    voice_profile_id: null,
    subtitle_style: $('qv-sub-style')?.value || 'karaoke_style',
    subtitle_font: $('qv-font')?.value || 'Poppins-ExtraBold',
    subtitle_font_size: Number($('qv-font-size')?.value || 58),
    subtitle_position: $('qv-sub-pos')?.value || 'center',
    subtitle_keywords: keywords,
    animation_template: $('qv-anim-tpl')?.value || 'cinematic_reveal',
    music_style: $('qv-music-style')?.value || 'Emotional',
    music_asset_id: $('qv-music-asset')?.value || null,
    music_volume: Number($('qv-mvol')?.value || 0.18),
    music_ducking: Boolean($('qv-ducking')?.checked),
    visual_source: $('qv-visual-src')?.value || 'local',
    visual_asset_id: $('qv-visual-asset')?.value || null,
    background_blur: Number($('qv-blur')?.value || 2),
    overlay_darkness: Number($('qv-dark')?.value || 0.45),
    template_id: $('qv-template-apply')?.value || null,
    topic_hint: $('qv-topic')?.value?.trim() || null,
    fps: 30,
    quantity,
  };
}

async function autoLoadLatestProject() {
  try {
    const list = await qapi().listProjects(10);
    if (list?.length) {
      await loadProjectSilent(list[0].id);
    }
  } catch { /* ignore */ }
}

async function loadProjectSilent(projectId) {
  if (!projectId) return;
  try {
    QS.activeProjectId = projectId;
    if ($('qv-ed-proj-select')) $('qv-ed-proj-select').value = projectId;
    QS.bundle = await qapi().getProject(projectId);
    renderQuoteEditor();
    renderStoryboardEditor();
  } catch { /* ignore */ }
}

async function openProject(projectId) {
  try {
    QS.activeProjectId = projectId;
    if ($('qv-ed-proj-select')) $('qv-ed-proj-select').value = projectId;
    QS.bundle = await qapi().getProject(projectId);
    renderQuoteEditor();
    renderStoryboardEditor();
    switchTab('editor');
  } catch (e) {
    toast(`Gagal membuka project: ${e}`, true);
  }
}

function renderQuoteEditor() {
  const b = QS.bundle;
  if (!b) return;
  if ($('qv-ed-proj-meta')) {
    $('qv-ed-proj-meta').textContent = `${b.project.title} · ${b.project.niche} · ${b.project.duration_s}s · ${b.project.video_ratio}`;
  }
  const altBox = $('qv-ed-alternatives');
  if (altBox) {
    altBox.replaceChildren();
    for (const item of b.items || []) {
      const btn = el('button', { class: item.is_selected ? 'pri sm' : 'ghost sm', type: 'button' }, item.is_selected ? 'Terpilih' : 'Pilih');
      btn.onclick = async () => {
        QS.bundle = await qapi().selectItem(b.project.id, item.id);
        renderQuoteEditor();
        renderStoryboardEditor();
        toast('Quote terpilih & storyboard disinkronkan');
      };
      altBox.append(
        el('div', { class: 'dash-item' }, [
          el('div', {}, [
            el('strong', {}, item.hook || item.suggested_title),
            el('div', { class: 'hint' }, item.quote_text),
          ]),
          btn,
        ]),
      );
    }
  }
  const sel = (b.items || []).find((i) => i.is_selected) || b.items?.[0] || null;
  QS.selectedItem = sel;
  if (sel) {
    if ($('qv-ed-title')) $('qv-ed-title').value = sel.suggested_title || '';
    if ($('qv-ed-hook')) $('qv-ed-hook').value = sel.hook || '';
    if ($('qv-ed-quote')) $('qv-ed-quote').value = sel.quote_text || '';
    if ($('qv-ed-closing')) $('qv-ed-closing').value = sel.closing || '';
    if ($('qv-ed-main')) $('qv-ed-main').value = sel.main_message || '';
    if ($('qv-ed-caption')) $('qv-ed-caption').value = sel.caption || '';
    if ($('qv-ed-tags')) $('qv-ed-tags').value = (sel.hashtags || []).join(' ');
  }
}

function renderStoryboardEditor() {
  const sb = QS.bundle?.storyboard;
  const box = $('qv-sb-scenes');
  if (!box) return;
  box.replaceChildren();
  if (!sb || !sb.scenes?.length) {
    box.append(el('p', { class: 'hint' }, 'Belum ada storyboard. Generate quote atau klik "Rebuild Storyboard AI".'));
    return;
  }
  if ($('qv-sb-meta')) {
    $('qv-sb-meta').textContent = `${sb.scene_count} scene · Total durasi ${sb.total_duration_s.toFixed(1)} detik`;
  }
  for (const sc of sb.scenes) {
    const txt = el('textarea', { rows: '2', style: 'width:100%' }, sc.quote_text);
    const anim = el('select', {}, [
      'cinematic_reveal', 'fade_in', 'fade_out', 'typewriter', 'word_reveal',
      'zoom_in', 'slide_up', 'slide_left', 'blur_reveal', 'highlight_animation',
    ].map((a) => {
      const o = el('option', { value: a }, a);
      if (sc.animation === a) o.selected = true;
      return o;
    }));
    const pos = el('select', {}, ['top_center', 'center', 'bottom'].map((p) => {
      const o = el('option', { value: p }, p);
      if (sc.text_position === p) o.selected = true;
      return o;
    }));
    const saveBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Simpan Scene');
    saveBtn.onclick = async () => {
      try {
        await qapi().updateScene({
          ...sc,
          quote_text: txt.value,
          voice_segment: txt.value,
          animation: anim.value,
          text_position: pos.value,
        });
        toast(`Scene #${sc.scene_number} disimpan`);
      } catch (e) {
        toast(`Gagal simpan scene: ${e}`, true);
      }
    };
    box.append(
      el('div', { class: 'qv-scene-card' }, [
        el('div', { class: 'row between' }, [
          el('strong', {}, `Scene #${sc.scene_number} · ${sc.start_s.toFixed(1)}s – ${sc.end_s.toFixed(1)}s (${sc.music_cue})`),
          el('div', { class: 'row' }, [anim, pos, saveBtn]),
        ]),
        el('div', { class: 'mt' }, [txt]),
      ]),
    );
  }
}

async function refreshTemplates() {
  try {
    QS.templates = await qapi().listTemplates(null);
    const sel = $('qv-template-apply');
    if (sel) {
      sel.replaceChildren(el('option', { value: '' }, '— Pilih Template Bawaan / Kustom —'));
      for (const t of QS.templates) {
        sel.append(el('option', { value: t.id }, `${t.name} (${t.category})`));
      }
    }
    const list = $('qv-tpl-list');
    if (list) {
      list.replaceChildren();
      for (const t of QS.templates) {
        const useBtn = el('button', { class: 'pri sm', type: 'button' }, 'Pakai');
        useBtn.onclick = () => { applyTemplateToForm(t); switchTab('create'); toast(`Template "${t.name}" diterapkan`); };
        const dupBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Duplikasi');
        dupBtn.onclick = async () => { await qapi().duplicateTemplate(t.id, null); toast('Template diduplikasi'); refreshTemplates(); };
        const actions = [useBtn, dupBtn];
        if (!t.is_builtin) {
          const delBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Hapus');
          delBtn.onclick = async () => { await qapi().deleteTemplate(t.id); toast('Template dihapus'); refreshTemplates(); };
          actions.push(delBtn);
        }
        const pal = t.color_palette || {};
        const c1 = pal.primary || '#115e59';
        const c2 = pal.accent || '#f59e0b';
        list.append(
          el('div', { class: 'qv-tpl-card' }, [
            el('div', { class: 'row', style: 'gap:10px;min-width:0' }, [
              el('span', { class: 'qv-tpl-swatch', style: `background:linear-gradient(135deg, ${c1}, ${c2})` }),
              el('div', { style: 'min-width:0' }, [
                el('strong', {}, `${t.name}${t.is_builtin ? ' ★' : ''}`),
                el('div', { class: 'hint' }, `${t.category} · ${t.background_style} · ${t.font} · ${t.text_animation} · ${t.video_ratio}`),
              ]),
            ]),
            el('div', { class: 'row' }, actions),
          ]),
        );
      }
    }
  } catch { /* ignore */ }
}

function applyTemplateToForm(t) {
  if (!t) return;
  if ($('qv-visual-style')) $('qv-visual-style').value = t.background_style;
  if ($('qv-font')) $('qv-font').value = t.font;
  if ($('qv-anim-tpl')) $('qv-anim-tpl').value = t.text_animation;
  if ($('qv-music-style')) $('qv-music-style').value = t.music_style;
  if ($('qv-sub-style')) $('qv-sub-style').value = t.subtitle_style;
  if ($('qv-ratio')) $('qv-ratio').value = t.video_ratio;
  updateCreateLivePreview();
}

const QV_STYLE_BACKDROPS = {
  Cinematic: 'radial-gradient(circle at 30% 25%, #1e293b, #090d16)',
  Nature: 'radial-gradient(circle at 40% 20%, #14532d, #061710)',
  'Dark aesthetic': 'linear-gradient(160deg, #18181b, #050507)',
  Minimalist: 'linear-gradient(145deg, #1f2937, #0f172a)',
  Luxury: 'radial-gradient(circle at 50% 20%, #451a03, #0c0a09)',
  Anime: 'linear-gradient(135deg, #312e81, #1e1b4b)',
  Urban: 'linear-gradient(145deg, #0f172a, #1e293b)',
  Abstract: 'linear-gradient(135deg, #134e4a, #1e1b4b)',
};

let _prevAssetIdLoaded = '';
let _prevAssetUrl = '';

function renderVisualStyleSwatches() {
  const box = $('qv-style-swatches');
  const sel = $('qv-visual-style');
  if (!box || !sel) return;
  const current = sel.value || 'Cinematic';
  box.replaceChildren(
    ...Object.entries(QV_STYLE_BACKDROPS).map(([name, bg]) => {
      const btn = el(
        'button',
        {
          class: `qv-style-chip${current === name ? ' on' : ''}`,
          type: 'button',
          onclick: () => {
            sel.value = name;
            renderVisualStyleSwatches();
            updateCreateLivePreview();
          },
        },
        el('span', { class: 'qv-style-dot', style: `background:${bg}` }),
        name,
      );
      return btn;
    }),
  );
}

async function updateCreateLivePreview() {
  const frame = $('qv-create-preview');
  const bgEl = $('qv-create-preview-bg');
  const imgEl = $('qv-create-preview-img');
  const vidEl = $('qv-create-preview-vid');
  const overlay = $('qv-create-preview-overlay');
  if (!frame) return;

  const ratio = $('qv-ratio')?.value || '9:16';
  const ratioLabel = ratio === '16:9' ? '16:9 · 1920×1080' : ratio === '1:1' ? '1:1 · 1080×1080' : '9:16 · 1080×1920';
  if (ratio === '16:9') {
    frame.style.width = '284px';
    frame.style.height = '160px';
  } else if (ratio === '1:1') {
    frame.style.width = '220px';
    frame.style.height = '220px';
  } else {
    frame.style.width = '168px';
    frame.style.height = '298px';
  }
  if ($('qv-prev-ratio-badge')) $('qv-prev-ratio-badge').textContent = ratioLabel;

  const styleName = $('qv-visual-style')?.value || 'Cinematic';
  if (bgEl) bgEl.style.background = QV_STYLE_BACKDROPS[styleName] || QV_STYLE_BACKDROPS.Cinematic;
  renderVisualStyleSwatches();

  const pos = $('qv-sub-pos')?.value || 'center';
  frame.classList.remove('pos-top_center', 'pos-center', 'pos-bottom');
  frame.classList.add(`pos-${pos}`);

  const dark = Math.max(0, Math.min(0.85, parseFloat($('qv-dark')?.value || '0.25')));
  const blur = Math.max(0, Math.min(20, parseFloat($('qv-blur')?.value || '2')));
  const blurCss = blur > 0 ? `blur(${Math.min(8, blur * 0.5).toFixed(1)}px)` : 'none';
  if (bgEl) bgEl.style.filter = blurCss;
  if (imgEl) imgEl.style.filter = blurCss;
  if (vidEl) vidEl.style.filter = blurCss;
  if (overlay) {
    overlay.style.background = `rgba(0, 0, 0, ${dark.toFixed(2)})`;
  }

  // Tampilkan asset visual asli (gambar/video) jika dipilih pada #qv-visual-asset
  const assetId = $('qv-visual-asset')?.value || '';
  const asset = assetId ? (QS.assets || []).find((a) => a.id === assetId) : null;
  if (!asset || !asset.file_path) {
    _prevAssetIdLoaded = '';
    imgEl?.classList.add('hidden');
    if (vidEl) {
      vidEl.classList.add('hidden');
      vidEl.pause();
      vidEl.removeAttribute('src');
    }
  } else if (_prevAssetIdLoaded !== asset.id) {
    _prevAssetIdLoaded = asset.id;
    try {
      const isVid = asset.asset_type === 'video';
      const url = await mediaBlobUrl(asset.file_path, isVid ? 'video/mp4' : 'image/jpeg', false);
      _prevAssetUrl = url;
      if (isVid && vidEl) {
        imgEl?.classList.add('hidden');
        vidEl.src = _prevAssetUrl;
        vidEl.classList.remove('hidden');
        vidEl.play().catch(() => {});
      } else if (imgEl) {
        vidEl?.classList.add('hidden');
        vidEl?.pause();
        imgEl.src = _prevAssetUrl;
        imgEl.classList.remove('hidden');
      }
    } catch (_) {
      imgEl?.classList.add('hidden');
      vidEl?.classList.add('hidden');
    }
  }

  const niche = $('qv-custom-niche')?.value?.trim() || $('qv-niche')?.value || 'Motivasi';
  const voice = $('qv-voice-preset')?.value || 'Male';
  const durSel = $('qv-dur')?.value || '30';
  const durVal = durSel === 'custom' ? ($('qv-dur-custom')?.value || '30') : durSel;

  if ($('qv-prev-niche-pill')) $('qv-prev-niche-pill').textContent = niche;
  if ($('qv-prev-style-pill')) $('qv-prev-style-pill').textContent = styleName;
  if ($('qv-prev-voice-pill')) $('qv-prev-voice-pill').textContent = voice;
  if ($('qv-prev-dur-pill')) $('qv-prev-dur-pill').textContent = `${durVal}d`;

  const qTextEl = $('qv-prev-quote-text');
  if (qTextEl) {
    const topic = $('qv-topic')?.value?.trim();
    const title = $('qv-title')?.value?.trim();
    qTextEl.textContent = topic || title || 'Disiplin mengalahkan motivasi saat hari terasa berat.';
    const fsize = parseFloat($('qv-font-size')?.value || '58');
    qTextEl.style.fontSize = `${Math.round(Math.max(12, Math.min(20, fsize * 0.26)))}px`;
    const fontName = $('qv-font')?.value || 'Poppins-ExtraBold';
    qTextEl.style.textTransform = ['Anton', 'BebasNeue', 'ArchivoBlack'].includes(fontName) ? 'uppercase' : 'none';
  }
}

async function refreshAssets() {
  try {
    QS.assets = await qapi().listAssets(null);
    const visSel = $('qv-visual-asset');
    const musSel = $('qv-music-asset');
    if (visSel) {
      visSel.replaceChildren(el('option', { value: '' }, 'Otomatis sesuai style'));
      for (const a of QS.assets.filter((x) => x.asset_type === 'image' || x.asset_type === 'video')) {
        visSel.append(el('option', { value: a.id }, `${a.name} (${a.source_type})`));
      }
    }
    if (musSel) {
      musSel.replaceChildren(el('option', { value: '' }, 'Otomatis / Procedural BGM'));
      for (const a of QS.assets.filter((x) => x.asset_type === 'audio')) {
        musSel.append(el('option', { value: a.id }, `${a.name} [${a.category}]`));
      }
    }
    const list = $('qv-assets-list');
    if (list) {
      list.replaceChildren();
      if (!QS.assets.length) {
        list.append(el('p', { class: 'hint' }, 'Belum ada asset musik/visual lokal.'));
      } else {
        for (const a of QS.assets) {
          const del = el('button', { class: 'ghost sm', type: 'button' }, 'Hapus');
          del.onclick = async () => { await qapi().deleteAsset(a.id); toast('Asset dihapus'); refreshAssets(); };
          list.append(
            el('div', { class: 'dash-item' }, [
              el('div', {}, [
                el('strong', {}, `${a.name} (${a.asset_type})`),
                el('div', { class: 'hint' }, `${a.source_type} · ${a.license_info}`),
              ]),
              del,
            ]),
          );
        }
      }
    }
  } catch { /* ignore */ }
}

async function refreshVoiceProfiles() {
  try {
    const profiles = await qapi().listVoiceProfiles();
    const list = $('qv-vp-list');
    if (!list) return;
    list.replaceChildren();
    for (const p of profiles) {
      const actions = [];
      if (!p.is_builtin) {
        const del = el('button', { class: 'ghost sm', type: 'button' }, 'Hapus');
        del.onclick = async () => { await qapi().deleteVoiceProfile(p.id); toast('Profil dihapus'); refreshVoiceProfiles(); };
        actions.push(del);
      }
      list.append(
        el('div', { class: 'dash-item' }, [
          el('div', {}, [
            el('strong', {}, `${p.name}${p.is_builtin ? ' ★' : ''}`),
            el('div', { class: 'hint' }, `${p.gender} · ${p.style} · ${p.language} · speed ${p.speed}x · pitch ${p.pitch}`),
          ]),
          el('div', { class: 'row' }, actions),
        ]),
      );
    }
  } catch { /* ignore */ }
}

async function refreshJobs() {
  try {
    QS.jobs = await qapi().listJobs(60);
    const list = $('qv-jobs-list');
    if (list) {
      list.replaceChildren();
      if (!QS.jobs.length) {
        list.append(el('p', { class: 'hint' }, 'Antrean render kosong.'));
      } else {
        for (const j of QS.jobs) {
          const isRunning = ['pending', 'generating_quote', 'generating_voice', 'preparing_visual', 'rendering'].includes(j.status);
          const btns = [];
          if (isRunning) {
            const cBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Cancel');
            cBtn.onclick = async () => { await qapi().cancelJob(j.id); toast('Permintaan cancel dikirim'); refreshJobs(); };
            btns.push(cBtn);
          }
          if (j.status === 'failed' || j.status === 'cancelled') {
            const rBtn = el('button', { class: 'pri sm', type: 'button' }, 'Retry');
            rBtn.onclick = async () => { await qapi().retryJob(j.id); toast('Job dijalankan ulang'); refreshJobs(); };
            btns.push(rBtn);
          }
          if (j.status === 'completed' && j.output_path) {
            const pBtn = el('button', { class: 'pri sm', type: 'button' }, 'Preview');
            pBtn.onclick = () => previewRenderedVideo(j.output_path);
            btns.push(pBtn);
          }
          const lBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Log');
          lBtn.onclick = async () => {
            const logs = await qapi().listJobLogs(j.id);
            const pre = $('qv-job-logs');
            if (pre) {
              pre.classList.remove('hidden');
              pre.textContent = logs.map((l) => `[${l.created_at}] [${l.level.toUpperCase()}] (${l.stage}) ${l.message}`).join('\n') || 'Tidak ada log.';
            }
          };
          btns.push(lBtn);

          list.append(
            el('div', { class: 'block' }, [
              el('div', { class: 'row between' }, [
                el('div', {}, [
                  el('strong', {}, `${j.status.toUpperCase()} — ${Math.round(j.progress)}%`),
                  el('div', { class: 'hint' }, `${j.current_step}${j.error_message ? ` · Error: ${j.error_message}` : ''}`),
                ]),
                el('div', { class: 'row' }, btns),
              ]),
              el('div', { class: 'meter mt' }, [el('span', { style: `width:${Math.min(100, Math.max(0, j.progress))}%` })]),
            ]),
          );
        }
      }
    }

    // Update Generated Videos Library
    const lib = $('qv-lib-list');
    if (lib) {
      lib.replaceChildren();
      const completed = QS.jobs.filter((j) => j.status === 'completed' && j.output_path);
      if (!completed.length) {
        lib.append(el('p', { class: 'hint' }, 'Belum ada video quote yang selesai dirender.'));
      } else {
        for (const j of completed) {
          const playBtn = el('button', { class: 'pri sm', type: 'button' }, 'Putar');
          playBtn.onclick = () => previewRenderedVideo(j.output_path);
          const showBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Folder');
          showBtn.onclick = () => window.aryoclip?.showItem?.(j.output_path);
          lib.append(
            el('div', { class: 'dash-item' }, [
              el('div', {}, [
                el('strong', {}, j.output_path.split(/[\\/]/).pop()),
                el('div', { class: 'hint' }, j.completed_at || j.updated_at),
              ]),
              el('div', { class: 'row' }, [playBtn, showBtn]),
            ]),
          );
        }
      }
    }

    const hasActive = QS.jobs.some((j) =>
      ['pending', 'generating_quote', 'generating_voice', 'preparing_visual', 'rendering'].includes(j.status),
    );
    clearTimeout(QS.pollTimer);
    if (hasActive) {
      QS.pollTimer = setTimeout(() => {
        refreshJobs();
        refreshDashboard();
      }, 1500);
    }
  } catch { /* ignore */ }
}

async function previewRenderedVideo(path) {
  switchTab('library');
  const v = $('qv-lib-player');
  const empty = $('qv-lib-empty-player');
  if (!v) return;
  try {
    const url = await mediaBlobUrl(path, 'video/mp4', false);
    v.src = url;
    v.load();
    v.classList.remove('hidden');
    if (empty) empty.classList.add('hidden');
    await v.play().catch(() => {});
  } catch (e) {
    toast(`Gagal memutar video: ${e}`, true);
  }
}

async function refreshHistory() {
  try {
    QS.history = await qapi().listHistory(100);
    renderHistoryList();
  } catch { /* ignore */ }
}

function renderHistoryList() {
  const q = ($('qv-hist-search')?.value || '').trim().toLowerCase();
  const box = $('qv-hist-list');
  if (!box) return;
  box.replaceChildren();
  const filtered = QS.history.filter(
    (h) => !q || h.quote_text.toLowerCase().includes(q) || h.niche.toLowerCase().includes(q) || h.theme.toLowerCase().includes(q),
  );
  if (!filtered.length) {
    box.append(el('p', { class: 'hint' }, 'Belum ada riwayat generasi quote.'));
    return;
  }
  for (const h of filtered) {
    const right = [el('span', { class: 'hint' }, h.status)];
    if (h.output_path) {
      const playBtn = el('button', { class: 'pri sm', type: 'button' }, 'Putar');
      playBtn.onclick = () => previewRenderedVideo(h.output_path);
      const dirBtn = el('button', { class: 'ghost sm', type: 'button' }, 'Folder');
      dirBtn.onclick = () => window.aryoclip?.showItem?.(h.output_path);
      right.push(playBtn, dirBtn);
    }
    box.append(
      el('div', { class: 'dash-item' }, [
        el('div', {}, [
          el('strong', {}, `${h.niche} · ${h.theme} (${h.language})`),
          el('div', { class: 'hint' }, h.quote_text),
        ]),
        el('div', { class: 'row' }, right),
      ]),
    );
  }
}

// Event bindings
document.querySelectorAll('.qv-tab').forEach((b) => {
  b.addEventListener('click', () => switchTab(b.dataset.qvTab));
});

$('qv-refresh-all')?.addEventListener('click', loadQuoteVideo);
$('qv-quick-create')?.addEventListener('click', () => switchTab('create'));
$('qv-queue-refresh')?.addEventListener('click', refreshJobs);
$('qv-hist-search')?.addEventListener('input', renderHistoryList);
$('qv-ed-proj-select')?.addEventListener('change', (e) => {
  if (e.target.value) loadProjectSilent(e.target.value);
});

$('qv-apply-tpl-btn')?.addEventListener('click', () => {
  const id = $('qv-template-apply')?.value;
  const tpl = QS.templates.find((t) => t.id === id);
  if (tpl) {
    applyTemplateToForm(tpl);
    toast(`Template "${tpl.name}" diterapkan`);
  }
});

$('qv-create-edit-btn')?.addEventListener('click', async () => {
  try {
    const input = collectInput();
    const proj = await qapi().createProject(input);
    toast('Menghasilkan 3 variasi quote AI…');
    QS.activeProjectId = proj.id;
    QS.bundle = await qapi().generateQuotes(proj.id, 3);
    renderQuoteEditor();
    renderStoryboardEditor();
    refreshDashboard();
    switchTab('editor');
    toast('Quote AI & Storyboard siap diedit');
  } catch (e) {
    toast(`Gagal membuat quote: ${e}`, true);
  }
});

$('qv-batch-run-btn')?.addEventListener('click', async () => {
  try {
    const input = collectInput();
    const res = await qapi().startBatch(input);
    toast(`${res.count} video quote masuk antrean render`);
    switchTab('queue');
    refreshJobs();
    refreshDashboard();
  } catch (e) {
    toast(`Gagal memulai batch render: ${e}`, true);
  }
});

$('qv-ed-regen')?.addEventListener('click', async () => {
  if (!QS.activeProjectId) return toast('Pilih project dulu', true);
  try {
    QS.bundle = await qapi().generateQuotes(QS.activeProjectId, 3);
    renderQuoteEditor();
    renderStoryboardEditor();
    toast('3 alternatif quote baru dihasilkan');
  } catch (e) {
    toast(`Gagal regenerate: ${e}`, true);
  }
});

$('qv-ed-save')?.addEventListener('click', async () => {
  if (!QS.selectedItem) return toast('Tidak ada quote aktif', true);
  try {
    const tags = ($('qv-ed-tags')?.value || '')
      .split(/\s+/)
      .map((s) => s.trim())
      .filter(Boolean);
    await qapi().updateItem({
      ...QS.selectedItem,
      suggested_title: $('qv-ed-title')?.value || '',
      hook: $('qv-ed-hook')?.value || '',
      quote_text: $('qv-ed-quote')?.value || '',
      closing: $('qv-ed-closing')?.value || '',
      main_message: $('qv-ed-main')?.value || '',
      caption: $('qv-ed-caption')?.value || '',
      hashtags: tags,
    });
    QS.bundle = await qapi().getProject(QS.activeProjectId);
    renderQuoteEditor();
    toast('Perubahan quote disimpan');
  } catch (e) {
    toast(`Gagal simpan quote: ${e}`, true);
  }
});

$('qv-ed-to-sb')?.addEventListener('click', () => switchTab('storyboard'));

$('qv-sb-regen')?.addEventListener('click', async () => {
  if (!QS.activeProjectId) return toast('Pilih project dulu', true);
  try {
    await qapi().regenerateStoryboard(QS.activeProjectId);
    QS.bundle = await qapi().getProject(QS.activeProjectId);
    renderStoryboardEditor();
    toast('Storyboard berhasil diperbarui');
  } catch (e) {
    toast(`Gagal rebuild storyboard: ${e}`, true);
  }
});

$('qv-sb-render')?.addEventListener('click', async () => {
  if (!QS.activeProjectId) return toast('Pilih project dulu', true);
  try {
    await qapi().startRender(QS.activeProjectId);
    toast('Render video MP4 dimulai');
    switchTab('queue');
    refreshJobs();
  } catch (e) {
    toast(`Gagal mulai render: ${e}`, true);
  }
});

$('qv-tpl-save')?.addEventListener('click', async () => {
  try {
    await qapi().createTemplate({
      id: '',
      name: $('qv-tpl-name')?.value?.trim() || '',
      category: $('qv-tpl-cat')?.value?.trim() || 'Motivasi',
      background_style: $('qv-tpl-bg')?.value || 'Cinematic',
      font: $('qv-tpl-font')?.value || 'Poppins-ExtraBold',
      text_animation: $('qv-tpl-anim')?.value || 'cinematic_reveal',
      transition: 'crossfade',
      music_style: $('qv-tpl-music')?.value || 'Emotional',
      subtitle_style: 'karaoke_style',
      color_palette: { primary: $('qv-tpl-c1')?.value || '#FFFFFF', accent: $('qv-tpl-c2')?.value || '#F59E0B' },
      video_ratio: $('qv-tpl-ratio')?.value || '9:16',
      is_builtin: false,
      created_at: '',
      updated_at: '',
    });
    if ($('qv-tpl-name')) $('qv-tpl-name').value = '';
    toast('Template kustom disimpan');
    refreshTemplates();
  } catch (e) {
    toast(`Gagal simpan template: ${e}`, true);
  }
});

$('qv-vp-preview-btn')?.addEventListener('click', async () => {
  try {
    const path = await qapi().previewVoice(
      $('qv-vp-test-text')?.value || '',
      $('qv-vp-test-preset')?.value || 'Male',
      1.0,
      0,
    );
    const audio = $('qv-vp-audio');
    if (audio) {
      audio.src = await mediaBlobUrl(path, 'audio/wav', true);
      audio.classList.remove('hidden');
      audio.play().catch(() => {});
    }
    toast('Preview suara siap diputar');
  } catch (e) {
    toast(`Gagal preview suara: ${e}`, true);
  }
});

$('qv-vp-pick-sample')?.addEventListener('click', async () => {
  const picked = await window.aryoclip?.pickAudio?.();
  if (picked && $('qv-vp-sample')) $('qv-vp-sample').value = picked;
});

$('qv-vp-create')?.addEventListener('click', async () => {
  try {
    await qapi().createVoiceProfile({
      id: '',
      name: $('qv-vp-name')?.value?.trim() || '',
      gender: $('qv-vp-gender')?.value || 'male',
      style: 'custom',
      language: 'Indonesia',
      provider: 'system_tts',
      provider_voice_id: '',
      speed: 1.0,
      pitch: 0,
      sample_path: $('qv-vp-sample')?.value?.trim() || '',
      consent_confirmed: Boolean($('qv-vp-consent')?.checked),
      is_builtin: false,
      created_at: '',
      updated_at: '',
    });
    if ($('qv-vp-name')) $('qv-vp-name').value = '';
    if ($('qv-vp-sample')) $('qv-vp-sample').value = '';
    toast('Voice profile tersimpan');
    refreshVoiceProfiles();
  } catch (e) {
    toast(`Gagal simpan voice profile: ${e}`, true);
  }
});

$('qv-imp-music-btn')?.addEventListener('click', async () => {
  const p = await window.aryoclip?.pickAudio?.();
  if (!p) return;
  try {
    await qapi().importMusic(p, $('qv-imp-mus-cat')?.value || 'Emotional', null);
    toast('Musik latar berhasil diimpor');
    refreshAssets();
  } catch (e) {
    toast(`Gagal import musik: ${e}`, true);
  }
});

$('qv-imp-img-btn')?.addEventListener('click', async () => {
  const p = await window.aryoclip?.pickImage?.();
  if (!p) return;
  try {
    await qapi().importVisual(p, 'custom', null);
    toast('Gambar visual berhasil diimpor');
    refreshAssets();
  } catch (e) {
    toast(`Gagal import gambar: ${e}`, true);
  }
});

$('qv-imp-vid-btn')?.addEventListener('click', async () => {
  const p = await window.aryoclip?.pickVideo?.();
  if (!p) return;
  try {
    await qapi().importVisual(p, 'custom', null);
    toast('Video visual berhasil diimpor');
    refreshAssets();
  } catch (e) {
    toast(`Gagal import video: ${e}`, true);
  }
});

$('qv-gen-niche-vid-btn')?.addEventListener('click', async () => {
  try {
    const niche = $('qv-custom-niche')?.value?.trim() || $('qv-niche')?.value || 'Motivasi';
    const style = $('qv-visual-style')?.value || 'Cinematic';
    const ratio = $('qv-ratio')?.value || '9:16';
    toast(`Membuat video background niche "${niche}"…`);
    const asset = await qapi().generateNicheVideo(niche, style, ratio, 10);
    await refreshAssets();
    if ($('qv-visual-asset')) $('qv-visual-asset').value = asset.id;
    updateCreateLivePreview();
    toast(`Video background "${asset.name}" siap dipakai!`);
  } catch (e) {
    toast(`Gagal generate video niche: ${e}`, true);
  }
});

$('qv-open-settings-keys')?.addEventListener('click', () => {
  hooks.show?.('settings');
});

$('qv-auto-bg-btn')?.addEventListener('click', () => {
  const quoteText = $('qv-ed-quote')?.value?.trim() || $('qv-topic')?.value?.trim() || $('qv-title')?.value?.trim() || '';
  const ratio = $('qv-ratio')?.value || '9:16';
  hooks.show?.('bg-gen');
  hooks.loadBackgroundGenerator?.({
    quote_text: quoteText,
    ratio,
    quote_project_id: QS.activeProjectId || null,
  });
});

[
  'qv-ratio', 'qv-visual-style', 'qv-visual-asset', 'qv-niche', 'qv-custom-niche',
  'qv-voice-preset', 'qv-dur', 'qv-dur-custom', 'qv-font',
  'qv-font-size', 'qv-sub-pos', 'qv-blur', 'qv-dark', 'qv-topic', 'qv-title',
].forEach((id) => {
  $(id)?.addEventListener('input', updateCreateLivePreview);
  $(id)?.addEventListener('change', updateCreateLivePreview);
});
updateCreateLivePreview();

hooks.loadQuoteVideo = loadQuoteVideo;
