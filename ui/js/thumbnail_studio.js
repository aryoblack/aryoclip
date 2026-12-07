// Professional AI Thumbnail Studio & Interactive SaaS Editor for AryoClip
import { $, K, el, fmtDur, hooks, toast } from './core.js';

const tb = () => window.aryoclip?.thumbnail;

const TS = {
  initialized: false,
  presets: [],
  fonts: [],
  clips: [],
  projects: [],
  templates: [],
  selectedVideoId: '',
  currentBundle: null,
  activeVariationId: '',
  config: null,
  initialConfigSnapshot: null,
  selectedLayer: { kind: 'text', index: 0 }, // kind: 'text' | 'shape' | 'image'
  history: [],
  historyIndex: -1,
  previewMode: 'canvas',
  zoomMode: 'fit',
  pollTimer: null,
  renderTimer: null,
  currentImageUrl: '',
};

const VARIATION_LABELS = {
  cinematic_professional: 'A. Cinematic Professional',
  bold_viral_style: 'B. Bold Viral Style',
  minimalist_premium: 'C. Minimalist Premium',
};

function cloneCfg(cfg) {
  return JSON.parse(JSON.stringify(cfg));
}

function pushHistory(cfg) {
  if (!cfg) return;
  const snap = JSON.stringify(cfg);
  if (TS.historyIndex >= 0 && TS.history[TS.historyIndex] === snap) return;
  TS.history = TS.history.slice(0, TS.historyIndex + 1);
  TS.history.push(snap);
  if (TS.history.length > 40) TS.history.shift();
  TS.historyIndex = TS.history.length - 1;
  updateHistoryButtons();
}

function updateHistoryButtons() {
  if ($('ts-undo')) $('ts-undo').disabled = TS.historyIndex <= 0;
  if ($('ts-redo')) $('ts-redo').disabled = TS.historyIndex >= TS.history.length - 1;
}

function switchLeftTab(tab) {
  document.querySelectorAll('.ts-stab').forEach((b) => b.classList.toggle('on', b.dataset.tsLeft === tab));
  document.querySelectorAll('[data-ts-left-pane]').forEach((p) => {
    p.classList.toggle('hidden', p.dataset.tsLeftPane !== tab);
  });
}

function switchRightTab(tab) {
  document.querySelectorAll('.ts-rtab').forEach((b) => b.classList.toggle('on', b.dataset.tsRight === tab));
  document.querySelectorAll('[data-ts-right-pane]').forEach((p) => {
    p.classList.toggle('hidden', p.dataset.tsRightPane !== tab);
  });
}

function switchPreviewMode(mode) {
  TS.previewMode = mode;
  document.querySelectorAll('.ts-pmode').forEach((b) => b.classList.toggle('on', b.dataset.pmode === mode));
  $('ts-stage-wrap')?.classList.toggle('hidden', mode !== 'canvas');
  $('ts-mock-desktop')?.classList.toggle('hidden', mode !== 'yt-desktop');
  $('ts-mock-mobile')?.classList.toggle('hidden', mode !== 'yt-mobile');
  $('ts-mock-small')?.classList.toggle('hidden', mode !== 'small-feed');
  syncMockupViews();
}

function formatAspectLabel(cw, ch, explicitAr) {
  if (explicitAr) return explicitAr;
  const r = cw / Math.max(1, ch);
  if (Math.abs(r - 16 / 9) < 0.04) return '16:9 HD';
  if (Math.abs(r - 9 / 16) < 0.04) return '9:16 Vertical';
  if (Math.abs(r - 1) < 0.04) return '1:1 Square';
  if (Math.abs(r - 4 / 5) < 0.04) return '4:5 Portrait';
  return `${cw}:${ch}`;
}

function applyStageZoom() {
  const stage = $('ts-stage');
  const vp = $('ts-viewport');
  if (!stage || !vp) return;
  const cw = TS.config?.canvas_width || TS.currentClipContext?.source_width || 1280;
  const ch = TS.config?.canvas_height || TS.currentClipContext?.source_height || 720;
  const aspect = cw / Math.max(1, ch);

  let dispW = 720;
  if (TS.zoomMode === 'fit') {
    const availW = Math.max(320, vp.clientWidth - 48);
    const availH = Math.max(220, vp.clientHeight - 48);
    dispW = Math.min(availW, availH * aspect);
  } else {
    const factor = parseFloat(TS.zoomMode) || 0.75;
    dispW = Math.round(cw * factor * 0.65);
  }
  const dispH = Math.round(dispW / aspect);
  stage.style.width = `${Math.max(200, dispW)}px`;
  stage.style.height = `${Math.max(146, dispH)}px`;
  const arLabel = formatAspectLabel(cw, ch, TS.config?.aspect_ratio);
  $('ts-canvas-dim-label').textContent = `${cw} × ${ch} px (${arLabel})`;
}

async function ensureInit() {
  const apiThumb = tb();
  if (!apiThumb) {
    $('ts-status-label').textContent = 'AI Thumbnail Studio membutuhkan runtime desktop Tauri AryoClip.';
    return false;
  }
  if (!TS.initialized) {
    TS.presets = await apiThumb.listPresets();
    TS.fonts = await apiThumb.listFonts();
    populateNicheSelect();
    populateFontSelect();
    TS.initialized = true;
  }
  await refreshClipsAndProjects();
  await refreshTemplates();
  return true;
}

function populateNicheSelect() {
  const sel = $('ts-niche-select');
  if (!sel) return;
  sel.innerHTML = '';
  for (const p of TS.presets) {
    sel.append(el('option', { value: p.id }, `${p.name} — ${p.default_font}`));
  }
  updateNicheCard();
}

function updateNicheCard() {
  const nicheId = $('ts-niche-select')?.value || 'podcast';
  const p = TS.presets.find((x) => x.id === nicheId) || TS.presets[0];
  const box = $('ts-niche-info');
  if (!box || !p) return;
  box.innerHTML = '';
  box.append(
    el('div', {}, el('b', {}, `${p.name}: `), p.description),
    el('div', { style: 'margin-top:4px;color:#99f6e4' }, `Layout: ${p.recommended_layout}`),
    el('div', { style: 'margin-top:2px;color:#94a3b8' }, `Strategi Headline: ${p.headline_strategy}`),
  );
}

function populateFontSelect() {
  const sel = $('ts-typo-font');
  if (!sel) return;
  sel.innerHTML = '';
  const list = TS.fonts.length ? TS.fonts : ['Anton', 'ArchivoBlack', 'BebasNeue', 'Poppins-ExtraBold', 'Poppins-SemiBold'];
  for (const f of list) {
    sel.append(el('option', { value: f }, f));
  }
}

async function refreshClipsAndProjects() {
  const apiThumb = tb();
  if (!apiThumb) return;
  TS.clips = await apiThumb.listClips(80);
  TS.projects = await apiThumb.listProjects(30);

  const sel = $('ts-clip-select');
  if (sel) {
    const prev = TS.selectedVideoId || sel.value;
    sel.innerHTML = '';
    if (!TS.clips.length) {
      sel.append(el('option', { value: '' }, 'Belum ada klip hasil clipping'));
    } else {
      for (const c of TS.clips) {
        const label = `#${c.rank} ${c.hook_title.slice(0, 42)} (${Math.round(c.end_s - c.start_s)}s)`;
        sel.append(el('option', { value: c.clip_id }, label));
      }
      if (prev && TS.clips.some((c) => c.clip_id === prev)) {
        sel.value = prev;
        TS.selectedVideoId = prev;
      } else {
        TS.selectedVideoId = TS.clips[0].clip_id;
        sel.value = TS.selectedVideoId;
      }
    }
  }
  renderProjectsHistory();
}

function renderProjectsHistory() {
  const box = $('ts-projects-list');
  if (!box) return;
  box.innerHTML = '';
  if (!TS.projects.length) {
    box.append(el('p', { class: 'hint' }, 'Belum ada proyek tersimpan.'));
    return;
  }
  for (const p of TS.projects.slice(0, 12)) {
    const row = el(
      'div',
      {
        class: `ts-layer-row${TS.currentBundle?.project?.id === p.id ? ' on' : ''}`,
        onclick: () => openProjectById(p.id),
      },
      el('div', { style: 'overflow:hidden;text-overflow:ellipsis;white-space:nowrap' },
        el('b', {}, p.title || 'Proyek'),
        el('div', { class: 'hint', style: 'font-size:10.5px' }, `${p.niche.toUpperCase()} · ${p.status}`)),
      el('span', { class: 'hint', style: 'font-size:11px' }, 'Buka →'),
    );
    box.append(row);
  }
}

async function refreshTemplates() {
  const apiThumb = tb();
  if (!apiThumb) return;
  TS.templates = await apiThumb.listTemplates(null);
  const box = $('ts-templates-list');
  if (!box) return;
  box.innerHTML = '';
  for (const t of TS.templates) {
    box.append(
      el(
        'div',
        { class: 'ts-layer-row', onclick: () => applyTemplateToCurrentDesign(t) },
        el('div', {},
          el('b', {}, t.name),
          el('div', { class: 'hint', style: 'font-size:10.5px' }, `Niche: ${t.niche}`)),
        el('button', { class: 'ghost sm', type: 'button' }, 'Pakai'),
      ),
    );
  }
}

function applyTemplateToCurrentDesign(tpl) {
  if (!TS.config) {
    toast('Pilih atau generate proyek terlebih dahulu.', true);
    return;
  }
  const keepBg = TS.config.background_image_path;
  const keepTs = TS.config.frame_timestamp_s;
  const keepImgs = cloneCfg(TS.config.image_layers || []);
  const keepHeadline = TS.config.text_layers?.find((l) => l.role === 'headline')?.text;

  const next = cloneCfg(tpl.template_config);
  next.background_image_path = keepBg;
  next.frame_timestamp_s = keepTs;
  next.image_layers = keepImgs;
  if (keepHeadline && next.text_layers?.length) {
    const hl = next.text_layers.find((l) => l.role === 'headline') || next.text_layers[0];
    hl.text = keepHeadline;
  }
  TS.config = next;
  pushHistory(TS.config);
  syncAllInspectorsFromConfig();
  scheduleLiveRender();
  toast(`Template "${tpl.name}" diterapkan.`);
}

async function selectClipVideo(videoId) {
  TS.selectedVideoId = videoId;
  const apiThumb = tb();
  if (!apiThumb || !videoId) return;

  try {
    const ctx = await apiThumb.getClipContext(videoId);
    renderClipMetadata(ctx);

    const existing = await apiThumb.getLatestForVideo(videoId);
    if (existing && existing.variations?.length) {
      loadBundleIntoStudio(existing);
    } else {
      TS.config = null;
      applyStageZoom();
      $('ts-project-name').value = `${ctx.hook_title.slice(0, 60)}`;
      $('ts-status-label').textContent = 'Klip siap. Klik ✨ Generate AI untuk membuat 3 variasi thumbnail profesional.';
    }
  } catch (e) {
    toast(e.message || String(e), true);
  }
}

function renderClipMetadata(ctx) {
  TS.currentClipContext = ctx || null;
  const box = $('ts-video-meta');
  if (!box || !ctx) return;
  const dur = Math.max(0.5, ctx.end_s - ctx.start_s);
  box.innerHTML = '';
  box.append(
    el('div', {}, el('b', {}, ctx.hook_title)),
    el('div', { style: 'margin-top:4px' }, `Sesi: ${ctx.session_title || 'Video Lokal'} · Durasi Klip: ${fmtDur(dur)}`),
    el('div', {}, `Resolusi Sumber: ${ctx.source_width}×${ctx.source_height} · Format: ${ctx.format}`),
    ctx.reason ? el('div', { style: 'margin-top:5px;color:#99f6e4' }, `Konteks AI: ${ctx.reason}`) : null,
    ctx.transcript_excerpt
      ? el('div', { style: 'margin-top:6px;padding:6px 8px;border-radius:6px;background:rgba(0,0,0,0.3);max-height:78px;overflow:auto;font-size:11px' },
          `"${ctx.transcript_excerpt.slice(0, 260)}${ctx.transcript_excerpt.length > 260 ? '…' : ''}"`)
      : null,
  );
  if ($('ts-custom-ts')) {
    $('ts-custom-ts').max = String(Math.max(1, Math.floor(ctx.duration_s)));
  }
}

async function openProjectById(projectId) {
  const apiThumb = tb();
  if (!apiThumb) return;
  try {
    const bundle = await apiThumb.getProject(projectId);
    loadBundleIntoStudio(bundle);
  } catch (e) {
    toast(e.message || String(e), true);
  }
}

function loadBundleIntoStudio(bundle) {
  TS.currentBundle = bundle;
  TS.selectedVideoId = bundle.project.video_id;
  if ($('ts-clip-select')) $('ts-clip-select').value = bundle.project.video_id;
  if ($('ts-project-name')) $('ts-project-name').value = bundle.project.title || 'Thumbnail Project';
  if ($('ts-niche-select') && bundle.project.niche) {
    $('ts-niche-select').value = bundle.project.niche;
    updateNicheCard();
  }
  if (bundle.clip_context) renderClipMetadata(bundle.clip_context);

  renderCandidateFrames(bundle.candidate_frames || []);
  renderAssetsGallery(bundle.assets || []);
  renderVariationsList(bundle.variations || []);
  renderProjectsHistory();

  const chosen = bundle.variations.find((v) => v.is_selected) || bundle.variations[0];
  if (chosen) {
    activateVariation(chosen);
  }
  const cacheNote = bundle.from_cache ? ' (Dimuat instan dari cache)' : '';
  $('ts-status-label').textContent = `Proyek aktif: ${bundle.variations.length} variasi siap diedit${cacheNote}.`;
}

function renderCandidateFrames(frames) {
  const grid = $('ts-frames-grid');
  if ($('ts-frame-count')) $('ts-frame-count').textContent = `${frames.length} frame`;
  if (!grid) return;
  grid.innerHTML = '';
  for (const f of frames) {
    const active = TS.config?.background_image_path === f.image_path;
    const card = el(
      'div',
      {
        class: `ts-frame-item${active ? ' on' : ''}`,
        title: `Ketajaman ${Math.round(f.sharpness_score)} · Skor ${Math.round(f.total_score)}`,
        onclick: () => {
          if (!TS.config) return;
          TS.config.background_mode = 'video_frame';
          TS.config.background_image_path = f.image_path;
          TS.config.frame_timestamp_s = f.timestamp_s;
          TS.config.composition.focal_x = f.focal_x;
          TS.config.composition.focal_y = f.focal_y;
          pushHistory(TS.config);
          renderCandidateFrames(frames);
          scheduleLiveRender();
        },
      },
      f.image_data_url ? el('img', { src: f.image_data_url, alt: `Frame ${f.timestamp_s.toFixed(1)}s` }) : null,
      el('div', { class: 'ts-frame-tag' },
        el('span', {}, `${f.timestamp_s.toFixed(1)}s`),
        el('span', {}, `★${Math.round(f.total_score)}`)),
    );
    grid.append(card);
  }
}

function renderAssetsGallery(assets) {
  const box = $('ts-assets-gallery');
  if (!box) return;
  box.innerHTML = '';
  const custom = assets.filter((a) => a.asset_type !== 'frame_candidate');
  if (!custom.length) {
    box.append(el('p', { class: 'hint', style: 'grid-column:1/-1' }, 'Belum ada aset upload kustom.'));
    return;
  }
  for (const a of custom) {
    box.append(
      el(
        'div',
        {
          class: 'ts-frame-item',
          title: `${a.asset_type}`,
          onclick: () => applyAssetToDesign(a),
        },
        a.asset_data_url ? el('img', { src: a.asset_data_url, alt: a.asset_type }) : null,
        el('div', { class: 'ts-frame-tag' }, el('span', {}, a.asset_type.replace('_', ' '))),
      ),
    );
  }
}

function applyAssetToDesign(asset) {
  if (!TS.config) return;
  if (asset.asset_type === 'custom_background') {
    TS.config.background_mode = 'custom_image';
    TS.config.background_image_path = asset.asset_path;
    TS.config.image_source = 'custom_upload';
  } else {
    const role = asset.asset_type === 'subject_image' ? 'subject' : 'overlay';
    const existingIdx = TS.config.image_layers.findIndex((l) => l.role === 'subject');
    if (role === 'subject' && existingIdx >= 0) {
      TS.config.image_layers[existingIdx].image_path = asset.asset_path;
      TS.selectedLayer = { kind: 'image', index: existingIdx };
    } else {
      TS.config.image_layers.push({
        id: `img-${Date.now()}`,
        role,
        image_path: asset.asset_path,
        x: role === 'subject' ? 0.56 : 0.72,
        y: role === 'subject' ? 0.08 : 0.10,
        width: role === 'subject' ? 0.40 : 0.18,
        height: role === 'subject' ? 0.88 : 0.24,
        crop_x: 0,
        crop_y: 0,
        crop_w: 1,
        crop_h: 1,
        opacity: 1,
        border_radius: 0,
        shadow_opacity: 0.55,
        rim_glow_color: TS.config.palette.accent_highlight,
        rim_glow_intensity: role === 'subject' ? 0.35 : 0,
        visible: true,
        locked: false,
        z_index: role === 'subject' ? 16 : 28,
      });
      TS.selectedLayer = { kind: 'image', index: TS.config.image_layers.length - 1 };
    }
  }
  pushHistory(TS.config);
  syncAllInspectorsFromConfig();
  scheduleLiveRender();
}

function renderVariationsList(variations) {
  const box = $('ts-variations-list');
  if (!box) return;
  box.innerHTML = '';
  for (const v of variations) {
    const score = v.design_config?.quality_report?.overall_score;
    const card = el(
      'div',
      {
        class: `ts-var-card${v.id === TS.activeVariationId ? ' on' : ''}`,
        onclick: async () => {
          activateVariation(v);
          try { await tb()?.selectVariation(v.id); } catch { /* ignore */ }
        },
      },
      v.image_data_url ? el('img', { src: v.image_data_url, alt: v.variation_type }) : null,
      el('div', { class: 'ts-var-foot' },
        el('b', {}, VARIATION_LABELS[v.variation_type] || v.variation_type),
        score != null ? el('span', { class: 'chip ok', style: 'font-size:10.5px' }, `QC ${score}`) : null),
    );
    box.append(card);
  }
}

function activateVariation(v) {
  TS.activeVariationId = v.id;
  TS.config = cloneCfg(v.design_config);
  TS.initialConfigSnapshot = cloneCfg(v.design_config);
  TS.history = [JSON.stringify(TS.config)];
  TS.historyIndex = 0;
  updateHistoryButtons();

  // Select main headline layer by default
  const hlIdx = (TS.config.text_layers || []).findIndex((t) => t.role === 'headline');
  TS.selectedLayer = { kind: 'text', index: Math.max(0, hlIdx) };

  if (v.image_data_url) {
    setDisplayedImage(v.image_data_url);
  } else {
    scheduleLiveRender();
  }

  if (TS.currentBundle?.variations) {
    renderVariationsList(TS.currentBundle.variations);
  }
  syncAllInspectorsFromConfig();
  applyStageZoom();
}

function setDisplayedImage(dataUrl) {
  TS.currentImageUrl = dataUrl;
  const img = $('ts-render-img');
  if (img && dataUrl) img.src = dataUrl;
  syncMockupViews();
  renderInteractiveGizmos();
}

function syncMockupViews() {
  const url = TS.currentImageUrl;
  const title = $('ts-project-name')?.value || TS.currentBundle?.clip_context?.hook_title || 'Video Kreator Profesional';
  if ($('ts-mock-desk-img') && url) $('ts-mock-desk-img').src = url;
  if ($('ts-mock-mob-img') && url) $('ts-mock-mob-img').src = url;
  if ($('ts-mock-small-img') && url) $('ts-mock-small-img').src = url;
  if ($('ts-mock-desk-title')) $('ts-mock-desk-title').textContent = title;
  if ($('ts-mock-mob-title')) $('ts-mock-mob-title').textContent = title;
  if ($('ts-mock-small-title')) $('ts-mock-small-title').textContent = title;

  const qc = TS.config?.quality_report;
  const pill = $('ts-small-readability-badge');
  if (pill && qc) {
    const ok = qc.small_preview_readable;
    pill.classList.toggle('warn', !ok);
    pill.textContent = ok
      ? `✓ Terbaca jelas di ukuran kecil (Kontras ${qc.contrast_ratio}:1)`
      : `⚠ Teks agak kecil/padat di 168×94 — perbesar font atau kurangi kata`;
  }
}

function syncAllInspectorsFromConfig() {
  const cfg = TS.config;
  if (!cfg) return;

  if ($('ts-provider-note')) {
    $('ts-provider-note').textContent = cfg.image_provider_note || '';
  }

  // Quality Control & AI Headlines
  renderQualityReport(cfg.quality_report);
  renderAiHeadlines(cfg.ai_headlines || TS.currentBundle?.project?.metadata_json?.headline_alternatives || []);

  // Layers list
  renderLayersPanel();

  // Typography inspector (bound to selected text layer, or main headline)
  const tl = getActiveTextLayer();
  if (tl) {
    $('ts-typo-text').value = tl.text || '';
    $('ts-typo-font').value = tl.font_family || 'Anton';
    $('ts-typo-align').value = tl.align || 'left';
    $('ts-typo-size').value = Math.round(tl.font_size || 96);
    $('ts-typo-size-val').textContent = String(Math.round(tl.font_size || 96));
    $('ts-typo-mw').value = tl.max_width ?? 0.50;
    $('ts-typo-mw-val').textContent = `${Math.round((tl.max_width ?? 0.50) * 100)}%`;
    $('ts-typo-color').value = normHex(tl.color, '#ffffff');
    $('ts-typo-hi-color').value = normHex(tl.highlight_color, '#ffd60a');
    $('ts-typo-stroke-color').value = normHex(tl.stroke_color, '#07090e');
    $('ts-typo-stroke').value = tl.stroke_width ?? 8;
    $('ts-typo-stroke-val').textContent = String(tl.stroke_width ?? 8);
    $('ts-typo-shadow').value = tl.shadow_opacity ?? 0.82;
    $('ts-typo-shadow-val').textContent = `${Math.round((tl.shadow_opacity ?? 0.82) * 100)}%`;
    $('ts-typo-rot').value = tl.rotation_deg ?? 0;
    $('ts-typo-rot-val').textContent = `${tl.rotation_deg ?? 0}°`;
    $('ts-typo-autofit').checked = Boolean(tl.auto_fit);
    $('ts-typo-hilast').checked = Boolean(tl.highlight_last_line);
    $('ts-typo-grad').checked = Boolean(tl.gradient_fill);
    $('ts-typo-box').checked = Boolean(tl.background_box);
    $('ts-typo-box-opts').classList.toggle('hidden', !tl.background_box);
    $('ts-typo-box-col').value = normHex(tl.background_color, '#dc2626');
    $('ts-typo-box-op').value = tl.background_opacity ?? 0.92;
  }

  // Palette & Background
  $('ts-bg-mode').value = cfg.background_mode === 'custom_image' || cfg.background_mode === 'solid_gradient'
    ? cfg.background_mode
    : 'video_frame';
  $('ts-pal-primary').value = normHex(cfg.palette.primary_text, '#ffffff');
  $('ts-pal-accent').value = normHex(cfg.palette.accent_highlight, '#ffd60a');
  $('ts-pal-sec').value = normHex(cfg.palette.secondary_accent, '#14b8a6');
  $('ts-pal-bg').value = normHex(cfg.palette.background_tint, '#0b1320');

  const shp = TS.selectedLayer.kind === 'shape' ? cfg.shape_layers?.[TS.selectedLayer.index] : null;
  $('ts-shape-color-box')?.classList.toggle('hidden', !shp);
  if (shp) {
    $('ts-shp-c1').value = normHex(shp.color, '#ffd60a');
    $('ts-shp-c2').value = normHex(shp.secondary_color, '#f59e0b');
    $('ts-shp-op').value = shp.opacity ?? 0.9;
  }

  const imgl = TS.selectedLayer.kind === 'image' ? cfg.image_layers?.[TS.selectedLayer.index] : null;
  $('ts-img-layer-inspector')?.classList.toggle('hidden', !imgl);
  if (imgl) {
    $('ts-il-w').value = imgl.width ?? 0.4;
    $('ts-il-w-val').textContent = `${Math.round((imgl.width ?? 0.4) * 100)}%`;
    $('ts-il-h').value = imgl.height ?? 0.88;
    $('ts-il-h-val').textContent = `${Math.round((imgl.height ?? 0.88) * 100)}%`;
    $('ts-il-cx').value = imgl.crop_x ?? 0;
    $('ts-il-cx-val').textContent = `${Math.round((imgl.crop_x ?? 0) * 100)}%`;
    $('ts-il-cy').value = imgl.crop_y ?? 0;
    $('ts-il-cy-val').textContent = `${Math.round((imgl.crop_y ?? 0) * 100)}%`;
    $('ts-il-cw').value = imgl.crop_w ?? 1;
    $('ts-il-cw-val').textContent = `${Math.round((imgl.crop_w ?? 1) * 100)}%`;
    $('ts-il-glow').value = imgl.rim_glow_intensity ?? 0.35;
    $('ts-il-glow-val').textContent = `${Math.round((imgl.rim_glow_intensity ?? 0.35) * 100)}%`;
  }

  // Composition
  const comp = cfg.composition;
  $('ts-comp-thirds').checked = Boolean(comp.rule_of_thirds);
  $('ts-comp-side').value = comp.subject_side || 'right_third';
  $('ts-comp-scale').value = comp.subject_scale ?? 1.1;
  $('ts-comp-scale-val').textContent = `${Number(comp.subject_scale ?? 1.1).toFixed(2)}×`;
  $('ts-comp-panx').value = comp.pan_x ?? 0;
  $('ts-comp-panx-val').textContent = Number(comp.pan_x ?? 0).toFixed(2);
  $('ts-comp-pany').value = comp.pan_y ?? 0;
  $('ts-comp-pany-val').textContent = Number(comp.pan_y ?? 0).toFixed(2);
  $('ts-comp-scrim-dir').value = comp.scrim_direction || 'left';
  $('ts-comp-scrim').value = comp.negative_space_scrim ?? 0.8;
  $('ts-comp-scrim-val').textContent = `${Math.round((comp.negative_space_scrim ?? 0.8) * 100)}%`;
  $('ts-comp-dof').value = comp.depth_of_field_blur ?? 6;
  $('ts-comp-dof-val').textContent = String(comp.depth_of_field_blur ?? 6);
  $('ts-comp-border').value = comp.border_px ?? 0;
  $('ts-comp-border-val').textContent = String(comp.border_px ?? 0);

  // Effects / Image Enhancement
  const enh = cfg.enhancement;
  $('ts-fx-autocorrect').checked = Boolean(enh.auto_color_correct);
  $('ts-fx-sharp').value = enh.sharpen ?? 0.65;
  $('ts-fx-sharp-val').textContent = Number(enh.sharpen ?? 0.65).toFixed(2);
  $('ts-fx-con').value = enh.contrast ?? 1.16;
  $('ts-fx-con-val').textContent = Number(enh.contrast ?? 1.16).toFixed(2);
  $('ts-fx-sat').value = enh.saturation ?? 1.20;
  $('ts-fx-sat-val').textContent = Number(enh.saturation ?? 1.20).toFixed(2);
  $('ts-fx-bri').value = enh.brightness ?? 0.02;
  $('ts-fx-bri-val').textContent = Number(enh.brightness ?? 0.02).toFixed(2);
  $('ts-fx-warm').value = enh.warmth ?? 0.05;
  $('ts-fx-warm-val').textContent = Number(enh.warmth ?? 0.05).toFixed(2);
  $('ts-fx-light').value = enh.cinematic_lighting ?? 0.45;
  $('ts-fx-light-val').textContent = `${Math.round((enh.cinematic_lighting ?? 0.45) * 100)}%`;
  $('ts-fx-iso').value = enh.subject_isolation ?? 0.50;
  $('ts-fx-iso-val').textContent = `${Math.round((enh.subject_isolation ?? 0.50) * 100)}%`;
  $('ts-fx-grade').value = enh.color_grading ?? 0.35;
  $('ts-fx-grade-val').textContent = `${Math.round((enh.color_grading ?? 0.35) * 100)}%`;
  $('ts-fx-vig').value = enh.vignette ?? 0.35;
  $('ts-fx-vig-val').textContent = `${Math.round((enh.vignette ?? 0.35) * 100)}%`;

  renderInteractiveGizmos();
}

function normHex(hex, fallback) {
  if (typeof hex !== 'string') return fallback;
  const h = hex.trim();
  return /^#[0-9a-fA-F]{6}$/.test(h) ? h.toLowerCase() : fallback;
}

function getActiveTextLayer() {
  if (!TS.config?.text_layers?.length) return null;
  if (TS.selectedLayer.kind === 'text' && TS.config.text_layers[TS.selectedLayer.index]) {
    return TS.config.text_layers[TS.selectedLayer.index];
  }
  return TS.config.text_layers[0];
}

function renderQualityReport(qc) {
  const scoreEl = $('ts-qc-score-badge');
  const gradeEl = $('ts-qc-grade');
  const warnBox = $('ts-qc-warnings');
  const listEl = $('ts-qc-checks');
  if (!scoreEl || !listEl) return;

  if (!qc) {
    scoreEl.textContent = '—';
    gradeEl.textContent = 'Menunggu render';
    warnBox?.classList.add('hidden');
    listEl.innerHTML = '';
    return;
  }

  scoreEl.textContent = String(qc.overall_score);
  gradeEl.textContent = `${qc.grade} · Kontras ${qc.contrast_ratio}:1`;
  if ($('ts-qc-disclaimer') && qc.disclaimer) {
    $('ts-qc-disclaimer').textContent = qc.disclaimer;
  }

  if (qc.warnings?.length) {
    warnBox.classList.remove('hidden');
    warnBox.innerHTML = qc.warnings.map((w) => `• ${w}`).join('<br>');
  } else {
    warnBox.classList.add('hidden');
  }

  listEl.innerHTML = '';
  for (const c of qc.checks || []) {
    const icon = c.status === 'pass' ? '✓' : c.status === 'warn' ? '!' : '✕';
    listEl.append(
      el('div', { class: 'ts-qc-item', title: c.detail },
        el('span', {}, c.label),
        el('span', { class: `ts-qc-dot ${c.status}` }, `${icon} ${c.score}`)),
    );
  }
}

function renderAiHeadlines(headlines) {
  const box = $('ts-headlines-chips');
  if (!box) return;
  box.innerHTML = '';
  if (!headlines.length) {
    box.append(el('p', { class: 'hint' }, 'Klik Generate AI atau ↻ Ide Baru untuk membuat saran headline pemicu penasaran.'));
    return;
  }
  for (const h of headlines) {
    box.append(
      el(
        'button',
        {
          class: 'ts-hl-chip',
          type: 'button',
          onclick: () => {
            const tl = getActiveTextLayer();
            if (!tl) return;
            tl.text = h;
            pushHistory(TS.config);
            syncAllInspectorsFromConfig();
            scheduleLiveRender();
          },
        },
        `⚡ ${h}`,
      ),
    );
  }
}

function renderLayersPanel() {
  const box = $('ts-layers-list');
  if (!box || !TS.config) return;
  box.innerHTML = '';

  const all = [];
  (TS.config.text_layers || []).forEach((l, index) => {
    all.push({ kind: 'text', index, z: l.z_index ?? 30, label: `𝐓 ${l.text.slice(0, 22) || 'Teks'}`, layer: l });
  });
  (TS.config.shape_layers || []).forEach((l, index) => {
    all.push({ kind: 'shape', index, z: l.z_index ?? 20, label: `◆ Shape: ${l.shape_type}`, layer: l });
  });
  (TS.config.image_layers || []).forEach((l, index) => {
    all.push({ kind: 'image', index, z: l.z_index ?? 15, label: `🖼 Image: ${l.role}`, layer: l });
  });
  all.sort((a, b) => b.z - a.z);

  for (const item of all) {
    const isSel = TS.selectedLayer.kind === item.kind && TS.selectedLayer.index === item.index;
    const row = el(
      'div',
      {
        class: `ts-layer-row${isSel ? ' on' : ''}`,
        onclick: () => {
          TS.selectedLayer = { kind: item.kind, index: item.index };
          syncAllInspectorsFromConfig();
          if (item.kind === 'text') switchRightTab('typo');
          else if (item.kind === 'shape') switchRightTab('color');
          else if (item.kind === 'image') switchLeftTab('assets');
        },
      },
      el('span', { style: 'overflow:hidden;text-overflow:ellipsis;white-space:nowrap' }, item.label),
      el('div', { class: 'ts-layer-btns' },
        el('button', {
          class: 'ghost sm',
          type: 'button',
          title: 'Tampilkan / Sembunyikan',
          onclick: (ev) => {
            ev.stopPropagation();
            item.layer.visible = !item.layer.visible;
            pushHistory(TS.config);
            syncAllInspectorsFromConfig();
            scheduleLiveRender();
          },
        }, item.layer.visible ? '👁' : '🚫'),
        el('button', {
          class: 'ghost sm',
          type: 'button',
          title: 'Kunci Posisi',
          onclick: (ev) => {
            ev.stopPropagation();
            item.layer.locked = !item.layer.locked;
            syncAllInspectorsFromConfig();
          },
        }, item.layer.locked ? '🔒' : '🔓'),
        el('button', {
          class: 'ghost sm',
          type: 'button',
          title: 'Naikkan Layer',
          onclick: (ev) => {
            ev.stopPropagation();
            item.layer.z_index = (item.layer.z_index || 10) + 5;
            pushHistory(TS.config);
            syncAllInspectorsFromConfig();
            scheduleLiveRender();
          },
        }, '↑'),
        el('button', {
          class: 'ghost sm',
          type: 'button',
          title: 'Hapus Layer',
          onclick: (ev) => {
            ev.stopPropagation();
            deleteLayerItem(item.kind, item.index);
          },
        }, '✕')),
    );
    box.append(row);
  }
}

function deleteLayerItem(kind, index) {
  if (!TS.config) return;
  if (kind === 'text') TS.config.text_layers.splice(index, 1);
  if (kind === 'shape') TS.config.shape_layers.splice(index, 1);
  if (kind === 'image') TS.config.image_layers.splice(index, 1);
  TS.selectedLayer = { kind: 'text', index: 0 };
  pushHistory(TS.config);
  syncAllInspectorsFromConfig();
  scheduleLiveRender();
}

// Interactive Drag-and-Drop & Resize Gizmos on Canvas
function renderInteractiveGizmos() {
  const hit = $('ts-hit-layer');
  if (!hit) return;
  hit.innerHTML = '';
  const cfg = TS.config;
  if (!cfg) return;

  const entries = [];
  (cfg.image_layers || []).forEach((l, idx) => {
    if (!l.visible) return;
    entries.push({
      kind: 'image',
      index: idx,
      label: l.role.toUpperCase(),
      x: l.x,
      y: l.y,
      w: l.width,
      h: l.height,
      locked: l.locked,
      z: l.z_index ?? 15,
    });
  });
  (cfg.shape_layers || []).forEach((l, idx) => {
    if (!l.visible || l.shape_type === 'corner_frame' || l.shape_type === 'diagonal_slash') return;
    entries.push({
      kind: 'shape',
      index: idx,
      label: l.shape_type,
      x: l.x,
      y: l.y,
      w: Math.max(0.06, l.width),
      h: Math.max(0.03, l.height),
      locked: l.locked,
      z: l.z_index ?? 20,
    });
  });
  (cfg.text_layers || []).forEach((l, idx) => {
    if (!l.visible || !l.text?.trim()) return;
    const estLines = Math.min(3, Math.max(1, Math.ceil((l.text.length * (l.font_size / 1280) * 0.52) / Math.max(0.2, l.max_width))));
    const hNorm = Math.min(0.55, Math.max(0.07, ((l.font_size || 80) / 720) * estLines * 1.12));
    const wNorm = Math.min(0.88, Math.max(0.18, l.max_width || 0.48));
    let leftX = l.x;
    if (l.align === 'center') leftX = l.x - wNorm * 0.5;
    if (l.align === 'right') leftX = l.x - wNorm;
    entries.push({
      kind: 'text',
      index: idx,
      label: l.role.toUpperCase(),
      x: Math.max(0.01, Math.min(0.92, leftX)),
      y: Math.max(0.01, Math.min(0.92, l.y)),
      w: wNorm,
      h: hNorm,
      locked: l.locked,
      z: l.z_index ?? 30,
    });
  });

  entries.sort((a, b) => a.z - b.z);
  for (const item of entries) {
    const isSel = TS.selectedLayer.kind === item.kind && TS.selectedLayer.index === item.index;
    const gizmo = el('div', {
      class: `ts-gizmo${isSel ? ' selected' : ''}`,
      style: `left:${item.x * 100}%;top:${item.y * 100}%;width:${item.w * 100}%;height:${item.h * 100}%`,
    });
    if (isSel) {
      gizmo.append(el('span', { class: 'ts-gizmo-tag' }, item.locked ? `🔒 ${item.label}` : item.label));
      if (!item.locked) {
        const handle = el('span', { class: 'ts-gizmo-handle', title: 'Tarik untuk ubah ukuran' });
        bindGizmoResize(handle, gizmo, item);
        gizmo.append(handle);
      }
    }
    bindGizmoDrag(gizmo, item);
    hit.append(gizmo);
  }
}

function bindGizmoDrag(gizmo, item) {
  gizmo.addEventListener('pointerdown', (ev) => {
    if (ev.target.classList.contains('ts-gizmo-handle')) return;
    ev.stopPropagation();
    TS.selectedLayer = { kind: item.kind, index: item.index };
    syncAllInspectorsFromConfig();
    if (item.locked) return;

    const stage = $('ts-stage');
    const rect = stage.getBoundingClientRect();
    const startClientX = ev.clientX;
    const startClientY = ev.clientY;

    const targetObj = getLayerObject(item.kind, item.index);
    if (!targetObj) return;
    const origX = targetObj.x;
    const origY = targetObj.y;
    const origBoxX = item.x;
    const origBoxY = item.y;

    const onMove = (mev) => {
      const dx = (mev.clientX - startClientX) / Math.max(1, rect.width);
      const dy = (mev.clientY - startClientY) / Math.max(1, rect.height);
      targetObj.x = Math.max(0.01, Math.min(0.95, origX + dx));
      targetObj.y = Math.max(0.01, Math.min(0.93, origY + dy));
      const newBoxX = Math.max(0.0, Math.min(0.95, origBoxX + dx));
      const newBoxY = Math.max(0.0, Math.min(0.95, origBoxY + dy));
      gizmo.style.left = `${newBoxX * 100}%`;
      gizmo.style.top = `${newBoxY * 100}%`;
    };

    const onUp = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      pushHistory(TS.config);
      scheduleLiveRender(60);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  });
}

function bindGizmoResize(handle, gizmo, item) {
  handle.addEventListener('pointerdown', (ev) => {
    ev.stopPropagation();
    const stage = $('ts-stage');
    const rect = stage.getBoundingClientRect();
    const startX = ev.clientX;
    const startY = ev.clientY;
    const targetObj = getLayerObject(item.kind, item.index);
    if (!targetObj) return;

    const origW = item.kind === 'text' ? (targetObj.max_width || 0.48) : targetObj.width;
    const origH = item.kind === 'text' ? (targetObj.font_size || 92) : targetObj.height;

    const onMove = (mev) => {
      const dx = (mev.clientX - startX) / Math.max(1, rect.width);
      const dy = (mev.clientY - startY) / Math.max(1, rect.height);
      if (item.kind === 'text') {
        targetObj.max_width = Math.max(0.20, Math.min(0.90, origW + dx));
        targetObj.font_size = Math.round(Math.max(24, Math.min(165, origH + dy * 240)));
        gizmo.style.width = `${targetObj.max_width * 100}%`;
      } else {
        targetObj.width = Math.max(0.03, Math.min(1.2, origW + dx));
        targetObj.height = Math.max(0.01, Math.min(1.2, origH + dy));
        gizmo.style.width = `${targetObj.width * 100}%`;
        gizmo.style.height = `${targetObj.height * 100}%`;
      }
    };

    const onUp = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      pushHistory(TS.config);
      syncAllInspectorsFromConfig();
      scheduleLiveRender(60);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  });
}

function getLayerObject(kind, index) {
  if (!TS.config) return null;
  if (kind === 'text') return TS.config.text_layers?.[index];
  if (kind === 'shape') return TS.config.shape_layers?.[index];
  if (kind === 'image') return TS.config.image_layers?.[index];
  return null;
}

function scheduleLiveRender(delayMs = 150) {
  clearTimeout(TS.renderTimer);
  TS.renderTimer = setTimeout(runLiveRender, delayMs);
}

async function runLiveRender() {
  const apiThumb = tb();
  if (!apiThumb || !TS.config) return;
  try {
    const res = await apiThumb.renderPreview(TS.config, 1280);
    TS.config.quality_report = res.quality_report;
    setDisplayedImage(res.image_data_url);
    renderQualityReport(res.quality_report);
  } catch (e) {
    $('ts-status-label').textContent = `Render preview gagal: ${e.message || e}`;
  }
}

async function triggerGeneration(targetVariation = null, forceRegenerate = false) {
  const apiThumb = tb();
  if (!apiThumb) return;
  const videoId = $('ts-clip-select')?.value || TS.selectedVideoId;
  if (!videoId) {
    toast('Pilih video klip terlebih dahulu.', true);
    return;
  }
  TS.selectedVideoId = videoId;
  const req = {
    video_id: videoId,
    project_id: targetVariation && TS.currentBundle?.project?.id ? TS.currentBundle.project.id : null,
    niche: $('ts-niche-select')?.value || null,
    custom_headline_hint: ($('ts-headline-hint')?.value || '').trim() || null,
    target_variation: targetVariation,
    use_ai_image_provider: Boolean($('ts-use-ai-img')?.checked),
    force_regenerate: forceRegenerate || Boolean(targetVariation),
  };

  try {
    const prog = await apiThumb.startGenerate(req);
    showProgressUI(prog);
    startProgressPolling();
  } catch (e) {
    toast(e.message || String(e), true);
  }
}

function showProgressUI(prog) {
  const pill = $('ts-progress-pill');
  if (!pill) return;
  const running = prog.status === 'running';
  pill.classList.toggle('hidden', !running);
  $('ts-generate').disabled = running;
  if ($('ts-gen-all-btn')) $('ts-gen-all-btn').disabled = running;
  if (running) {
    $('ts-prog-text').textContent = `${prog.detail || prog.stage} (${prog.percent || 0}%)`;
    $('ts-status-label').textContent = prog.detail || 'Sedang memproses AI Thumbnail…';
  }
}

function startProgressPolling() {
  clearInterval(TS.pollTimer);
  TS.pollTimer = setInterval(async () => {
    const apiThumb = tb();
    if (!apiThumb) return;
    try {
      const prog = await apiThumb.getProgress();
      showProgressUI(prog);
      if (prog.status === 'completed' && prog.project_id) {
        clearInterval(TS.pollTimer);
        await openProjectById(prog.project_id);
        switchLeftTab('ai');
        toast('Thumbnail AI profesional selesai dibuat!');
      } else if (prog.status === 'failed') {
        clearInterval(TS.pollTimer);
        toast(prog.error || 'Gagal membuat thumbnail', true);
      } else if (prog.status === 'cancelled') {
        clearInterval(TS.pollTimer);
        toast('Pembuatan thumbnail dibatalkan.');
      }
    } catch {
      clearInterval(TS.pollTimer);
    }
  }, 400);
}

async function saveCurrentDesign() {
  const apiThumb = tb();
  if (!apiThumb || !TS.config || !TS.activeVariationId) {
    toast('Belum ada variasi aktif untuk disimpan.', true);
    return;
  }
  try {
    const newTitle = ($('ts-project-name')?.value || '').trim();
    if (newTitle && TS.currentBundle?.project?.id) {
      await apiThumb.renameProject(TS.currentBundle.project.id, newTitle);
    }
    const updated = await apiThumb.saveVariation(TS.activeVariationId, TS.config, true, true);
    if (updated.image_data_url) setDisplayedImage(updated.image_data_url);
    if (updated.design_config?.quality_report) {
      TS.config.quality_report = updated.design_config.quality_report;
      renderQualityReport(TS.config.quality_report);
    }
    if (TS.currentBundle?.variations) {
      const idx = TS.currentBundle.variations.findIndex((v) => v.id === updated.id);
      if (idx >= 0) TS.currentBundle.variations[idx] = updated;
      renderVariationsList(TS.currentBundle.variations);
    }
    toast('Desain thumbnail disimpan & dipasang ke klip!');
  } catch (e) {
    toast(e.message || String(e), true);
  }
}

async function uploadCustomImage(assetType) {
  const apiThumb = tb();
  if (!apiThumb || !TS.currentBundle?.project?.id) {
    toast('Generate atau buka proyek thumbnail terlebih dahulu sebelum upload aset.', true);
    return;
  }
  const picked = await K.pickImage();
  if (!picked) return;
  const filePath = K.pathForFile(picked);
  if (!filePath || typeof filePath !== 'string') return;

  try {
    const asset = await apiThumb.addAsset(TS.currentBundle.project.id, assetType, filePath);
    TS.currentBundle.assets = [...(TS.currentBundle.assets || []), asset];
    renderAssetsGallery(TS.currentBundle.assets);
    applyAssetToDesign(asset);
    toast('Gambar kustom berhasil dimuat ke kanvas.');
  } catch (e) {
    toast(e.message || String(e), true);
  }
}

async function runExport(useSaveAsDialog) {
  const apiThumb = tb();
  if (!apiThumb || !TS.activeVariationId || !TS.config) {
    toast('Pilih atau generate variasi thumbnail terlebih dahulu.', true);
    return;
  }
  // Ensure latest canvas edits are persisted before exporting
  await apiThumb.saveVariation(TS.activeVariationId, TS.config, true, Boolean($('ts-exp-attach')?.checked));

  const [wStr, hStr] = ($('ts-exp-preset')?.value || '1280x720').split('x');
  const width = parseInt(wStr, 10) || 1280;
  const height = parseInt(hStr, 10) || 720;
  const format = $('ts-exp-format')?.value || 'jpg';
  const quality = parseInt($('ts-exp-quality')?.value || '95', 10);

  let destination_path = null;
  if (useSaveAsDialog && window.aryoclip?.pickSaveThumbnail) {
    const slug = ($('ts-project-name')?.value || 'AryoClip_Thumbnail').replace(/[^a-zA-Z0-9_-]+/g, '_').slice(0, 40);
    const picked = await window.aryoclip.pickSaveThumbnail(`${slug}_${width}x${height}.${format}`, format);
    if (!picked) return;
    destination_path = picked;
  }

  try {
    const res = await apiThumb.exportThumbnail({
      variation_id: TS.activeVariationId,
      width,
      height,
      format,
      quality,
      destination_path,
      attach_to_clip: Boolean($('ts-exp-attach')?.checked),
    });

    const box = $('ts-exp-result');
    box.classList.remove('hidden');
    box.innerHTML = '';
    box.append(
      el('div', {}, el('b', {}, `✓ Berhasil diekspor (${res.width}×${res.height} ${res.format.toUpperCase()}, ${(res.size_bytes / 1024).toFixed(0)} KB)`)),
      el('div', { style: 'margin-top:3px;word-break:break-all;font-size:11px' }, res.output_path),
      el('div', { class: 'row mt', style: 'gap:6px' },
        el('button', {
          class: 'ghost sm',
          type: 'button',
          onclick: () => K.showItem?.(res.output_path),
        }, 'Tampilkan File di Explorer')),
    );
    toast('Thumbnail profesional berhasil diekspor!');
  } catch (e) {
    toast(e.message || String(e), true);
  }
}

// Event Listeners Wiring
function bindEvents() {
  document.querySelectorAll('.ts-stab').forEach((b) => {
    b.addEventListener('click', () => switchLeftTab(b.dataset.tsLeft));
  });
  document.querySelectorAll('.ts-rtab').forEach((b) => {
    b.addEventListener('click', () => switchRightTab(b.dataset.tsRight));
  });
  document.querySelectorAll('.ts-pmode').forEach((b) => {
    b.addEventListener('click', () => switchPreviewMode(b.dataset.pmode));
  });

  $('ts-clip-select')?.addEventListener('change', (ev) => selectClipVideo(ev.target.value));
  $('ts-refresh-clips')?.addEventListener('click', refreshClipsAndProjects);
  $('ts-niche-select')?.addEventListener('change', updateNicheCard);

  $('ts-generate')?.addEventListener('click', () => triggerGeneration(null, true));
  $('ts-gen-all-btn')?.addEventListener('click', () => triggerGeneration(null, true));
  $('ts-regen-var-btn')?.addEventListener('click', () => {
    const vt = TS.config?.variation_type || 'cinematic_professional';
    triggerGeneration(vt, true);
  });
  $('ts-cancel-gen')?.addEventListener('click', () => tb()?.cancelGenerate());
  $('ts-save')?.addEventListener('click', saveCurrentDesign);

  $('ts-undo')?.addEventListener('click', () => {
    if (TS.historyIndex > 0) {
      TS.historyIndex -= 1;
      TS.config = JSON.parse(TS.history[TS.historyIndex]);
      updateHistoryButtons();
      syncAllInspectorsFromConfig();
      scheduleLiveRender(40);
    }
  });
  $('ts-redo')?.addEventListener('click', () => {
    if (TS.historyIndex < TS.history.length - 1) {
      TS.historyIndex += 1;
      TS.config = JSON.parse(TS.history[TS.historyIndex]);
      updateHistoryButtons();
      syncAllInspectorsFromConfig();
      scheduleLiveRender(40);
    }
  });
  $('ts-reset')?.addEventListener('click', () => {
    if (!TS.initialConfigSnapshot) return;
    TS.config = cloneCfg(TS.initialConfigSnapshot);
    pushHistory(TS.config);
    syncAllInspectorsFromConfig();
    scheduleLiveRender(40);
    toast('Desain dikembalikan ke kondisi awal variasi.');
  });

  // Guides & Zoom
  $('ts-show-thirds')?.addEventListener('change', (ev) => {
    $('ts-thirds-overlay')?.classList.toggle('hidden', !ev.target.checked);
  });
  $('ts-show-safe')?.addEventListener('change', (ev) => {
    $('ts-safe-overlay')?.classList.toggle('hidden', !ev.target.checked);
  });
  $('ts-zoom-select')?.addEventListener('change', (ev) => {
    TS.zoomMode = ev.target.value;
    applyStageZoom();
  });
  $('ts-zoom-in')?.addEventListener('click', () => {
    const cur = TS.zoomMode === 'fit' ? 0.75 : parseFloat(TS.zoomMode);
    TS.zoomMode = String(Math.min(1.5, Math.round((cur + 0.25) * 100) / 100));
    $('ts-zoom-select').value = TS.zoomMode;
    applyStageZoom();
  });
  $('ts-zoom-out')?.addEventListener('click', () => {
    const cur = TS.zoomMode === 'fit' ? 0.75 : parseFloat(TS.zoomMode);
    TS.zoomMode = String(Math.max(0.5, Math.round((cur - 0.25) * 100) / 100));
    $('ts-zoom-select').value = TS.zoomMode;
    applyStageZoom();
  });
  window.addEventListener('resize', () => {
    if ($('view-thumbnail')?.classList.contains('on')) applyStageZoom();
  });

  // Custom Frame Timestamp Extractor
  $('ts-extract-ts-btn')?.addEventListener('click', async () => {
    if (!TS.currentBundle?.project?.id) {
      toast('Generate proyek terlebih dahulu.', true);
      return;
    }
    const ts = parseFloat($('ts-custom-ts')?.value || '1') || 0;
    try {
      const frame = await tb()?.extractFrame(TS.currentBundle.project.id, ts);
      if (frame) {
        TS.currentBundle.candidate_frames = [frame, ...(TS.currentBundle.candidate_frames || [])];
        TS.config.background_mode = 'video_frame';
        TS.config.background_image_path = frame.image_path;
        TS.config.frame_timestamp_s = frame.timestamp_s;
        pushHistory(TS.config);
        renderCandidateFrames(TS.currentBundle.candidate_frames);
        scheduleLiveRender(40);
        toast(`Frame detik ${ts.toFixed(1)}s diterapkan.`);
      }
    } catch (e) {
      toast(e.message || String(e), true);
    }
  });

  // AI Headline Regeneration
  $('ts-regen-headlines')?.addEventListener('click', async () => {
    if (!TS.selectedVideoId) return;
    const btn = $('ts-regen-headlines');
    btn.disabled = true;
    btn.textContent = 'Memikirkan…';
    try {
      const niche = $('ts-niche-select')?.value || 'podcast';
      const hint = ($('ts-headline-hint')?.value || '').trim() || null;
      const list = await tb()?.generateHeadlines(TS.selectedVideoId, niche, hint);
      if (list?.length) {
        if (TS.config) TS.config.ai_headlines = list;
        renderAiHeadlines(list);
        toast('Ide headline baru siap dipilih!');
      }
    } catch (e) {
      toast(e.message || String(e), true);
    } finally {
      btn.disabled = false;
      btn.textContent = '↻ Ide Baru';
    }
  });

  // Save Custom Template
  $('ts-save-tpl-btn')?.addEventListener('click', async () => {
    if (!TS.config) return;
    const name = ($('ts-new-tpl-name')?.value || '').trim();
    if (!name) {
      toast('Isi nama template terlebih dahulu.', true);
      return;
    }
    try {
      const niche = $('ts-niche-select')?.value || TS.config.niche || 'custom';
      await tb()?.saveTemplate(name, niche, TS.config);
      $('ts-new-tpl-name').value = '';
      await refreshTemplates();
      toast(`Template "${name}" disimpan!`);
    } catch (e) {
      toast(e.message || String(e), true);
    }
  });

  // Add Text & Shapes & Uploads
  $('ts-add-text-btn')?.addEventListener('click', () => {
    if (!TS.config) return;
    TS.config.text_layers.push({
      id: `txt-${Date.now()}`,
      role: 'custom',
      text: 'TEKS BARU',
      font_family: 'Poppins-ExtraBold',
      font_size: 46,
      auto_fit: true,
      x: 0.08,
      y: 0.68,
      max_width: 0.45,
      align: 'left',
      color: '#ffffff',
      highlight_color: TS.config.palette.accent_highlight,
      highlight_last_line: false,
      gradient_fill: false,
      stroke_width: 5,
      stroke_color: '#07090e',
      shadow_opacity: 0.75,
      shadow_offset_x: 4,
      shadow_offset_y: 5,
      shadow_blur: 8,
      background_box: true,
      background_color: TS.config.palette.badge_bg || '#dc2626',
      background_opacity: 0.92,
      background_padding: 10,
      uppercase: true,
      line_height: 1.08,
      letter_spacing: 1,
      rotation_deg: 0,
      visible: true,
      locked: false,
      z_index: 35,
    });
    TS.selectedLayer = { kind: 'text', index: TS.config.text_layers.length - 1 };
    pushHistory(TS.config);
    syncAllInspectorsFromConfig();
    switchRightTab('typo');
    scheduleLiveRender(40);
  });

  document.querySelectorAll('.ts-add-shape').forEach((btn) => {
    btn.addEventListener('click', () => {
      if (!TS.config) return;
      const stype = btn.dataset.shape;
      const dims = {
        accent_bar: [0.08, 0.28, 0.14, 0.014],
        pill: [0.08, 0.18, 0.22, 0.07],
        rect: [0.05, 0.62, 0.48, 0.24],
        circle: [0.62, 0.22, 0.16, 0.28],
        arrow: [0.42, 0.24, 0.11, 0.11],
        glow_orb: [0.56, 0.18, 0.34, 0.54],
        corner_frame: [0.035, 0.05, 0.93, 0.90],
        diagonal_slash: [0.45, 0.0, 0.04, 1.0],
      }[stype] || [0.1, 0.2, 0.2, 0.1];

      TS.config.shape_layers.push({
        id: `shp-${Date.now()}`,
        shape_type: stype,
        x: dims[0],
        y: dims[1],
        width: dims[2],
        height: dims[3],
        color: TS.config.palette.accent_highlight || '#ffd60a',
        secondary_color: TS.config.palette.secondary_accent || '#14b8a6',
        opacity: stype === 'glow_orb' ? 0.35 : 0.92,
        stroke_width: 3,
        rotation_deg: stype === 'diagonal_slash' ? -10 : 0,
        visible: true,
        locked: false,
        z_index: stype === 'glow_orb' ? 9 : 22,
      });
      TS.selectedLayer = { kind: 'shape', index: TS.config.shape_layers.length - 1 };
      pushHistory(TS.config);
      syncAllInspectorsFromConfig();
      scheduleLiveRender(40);
    });
  });

  $('ts-upload-bg')?.addEventListener('click', () => uploadCustomImage('custom_background'));
  $('ts-upload-subject')?.addEventListener('click', () => uploadCustomImage('subject_image'));
  $('ts-upload-overlay')?.addEventListener('click', () => uploadCustomImage('overlay'));

  // Typography Inspector Bindings
  const mutateText = (fn, commit = false) => {
    const tl = getActiveTextLayer();
    if (!tl) return;
    fn(tl);
    if (commit) pushHistory(TS.config);
    renderInteractiveGizmos();
    scheduleLiveRender();
  };

  $('ts-typo-text')?.addEventListener('input', (e) => mutateText((t) => { t.text = e.target.value; }, true));
  $('ts-typo-font')?.addEventListener('change', (e) => mutateText((t) => { t.font_family = e.target.value; }, true));
  $('ts-typo-align')?.addEventListener('change', (e) => mutateText((t) => { t.align = e.target.value; }, true));
  $('ts-typo-size')?.addEventListener('input', (e) => {
    $('ts-typo-size-val').textContent = e.target.value;
    mutateText((t) => { t.font_size = parseFloat(e.target.value); });
  });
  $('ts-typo-size')?.addEventListener('change', () => pushHistory(TS.config));
  $('ts-typo-mw')?.addEventListener('input', (e) => {
    $('ts-typo-mw-val').textContent = `${Math.round(parseFloat(e.target.value) * 100)}%`;
    mutateText((t) => { t.max_width = parseFloat(e.target.value); });
  });
  $('ts-typo-mw')?.addEventListener('change', () => pushHistory(TS.config));
  $('ts-typo-color')?.addEventListener('input', (e) => mutateText((t) => { t.color = e.target.value; }, true));
  $('ts-typo-hi-color')?.addEventListener('input', (e) => mutateText((t) => { t.highlight_color = e.target.value; }, true));
  $('ts-typo-stroke-color')?.addEventListener('input', (e) => mutateText((t) => { t.stroke_color = e.target.value; }, true));
  $('ts-typo-stroke')?.addEventListener('input', (e) => {
    $('ts-typo-stroke-val').textContent = e.target.value;
    mutateText((t) => { t.stroke_width = parseFloat(e.target.value); });
  });
  $('ts-typo-shadow')?.addEventListener('input', (e) => {
    $('ts-typo-shadow-val').textContent = `${Math.round(parseFloat(e.target.value) * 100)}%`;
    mutateText((t) => { t.shadow_opacity = parseFloat(e.target.value); });
  });
  $('ts-typo-rot')?.addEventListener('input', (e) => {
    $('ts-typo-rot-val').textContent = `${e.target.value}°`;
    mutateText((t) => { t.rotation_deg = parseFloat(e.target.value); });
  });
  $('ts-typo-autofit')?.addEventListener('change', (e) => mutateText((t) => { t.auto_fit = e.target.checked; }, true));
  $('ts-typo-hilast')?.addEventListener('change', (e) => mutateText((t) => { t.highlight_last_line = e.target.checked; }, true));
  $('ts-typo-grad')?.addEventListener('change', (e) => mutateText((t) => { t.gradient_fill = e.target.checked; }, true));
  $('ts-typo-box')?.addEventListener('change', (e) => {
    $('ts-typo-box-opts')?.classList.toggle('hidden', !e.target.checked);
    mutateText((t) => { t.background_box = e.target.checked; }, true);
  });
  $('ts-typo-box-col')?.addEventListener('input', (e) => mutateText((t) => { t.background_color = e.target.value; }, true));
  $('ts-typo-box-op')?.addEventListener('input', (e) => mutateText((t) => { t.background_opacity = parseFloat(e.target.value); }));

  // Palette, Shape & Image Layer Inspectors
  const mutateCfg = (fn, commit = false) => {
    if (!TS.config) return;
    fn(TS.config);
    if (commit) pushHistory(TS.config);
    scheduleLiveRender();
  };

  $('ts-bg-mode')?.addEventListener('change', (e) => mutateCfg((c) => { c.background_mode = e.target.value; }, true));
  $('ts-pal-primary')?.addEventListener('input', (e) => mutateCfg((c) => {
    c.palette.primary_text = e.target.value;
    const hl = getActiveTextLayer();
    if (hl) hl.color = e.target.value;
  }, true));
  $('ts-pal-accent')?.addEventListener('input', (e) => mutateCfg((c) => {
    c.palette.accent_highlight = e.target.value;
    const hl = getActiveTextLayer();
    if (hl) hl.highlight_color = e.target.value;
  }, true));
  $('ts-pal-sec')?.addEventListener('input', (e) => mutateCfg((c) => { c.palette.secondary_accent = e.target.value; }, true));
  $('ts-pal-bg')?.addEventListener('input', (e) => mutateCfg((c) => { c.palette.background_tint = e.target.value; }, true));

  $('ts-shp-c1')?.addEventListener('input', (e) => mutateCfg((c) => {
    const s = c.shape_layers?.[TS.selectedLayer.index];
    if (s) s.color = e.target.value;
  }, true));
  $('ts-shp-c2')?.addEventListener('input', (e) => mutateCfg((c) => {
    const s = c.shape_layers?.[TS.selectedLayer.index];
    if (s) s.secondary_color = e.target.value;
  }, true));
  $('ts-shp-op')?.addEventListener('input', (e) => mutateCfg((c) => {
    const s = c.shape_layers?.[TS.selectedLayer.index];
    if (s) s.opacity = parseFloat(e.target.value);
  }));

  const bindImgSlider = (id, valId, field) => {
    $(id)?.addEventListener('input', (e) => {
      const v = parseFloat(e.target.value);
      $(valId).textContent = `${Math.round(v * 100)}%`;
      mutateCfg((c) => {
        const im = c.image_layers?.[TS.selectedLayer.index];
        if (im) im[field] = v;
      });
      renderInteractiveGizmos();
    });
    $(id)?.addEventListener('change', () => pushHistory(TS.config));
  };
  bindImgSlider('ts-il-w', 'ts-il-w-val', 'width');
  bindImgSlider('ts-il-h', 'ts-il-h-val', 'height');
  bindImgSlider('ts-il-cx', 'ts-il-cx-val', 'crop_x');
  bindImgSlider('ts-il-cy', 'ts-il-cy-val', 'crop_y');
  bindImgSlider('ts-il-cw', 'ts-il-cw-val', 'crop_w');
  bindImgSlider('ts-il-glow', 'ts-il-glow-val', 'rim_glow_intensity');

  // Composition Bindings
  $('ts-comp-thirds')?.addEventListener('change', (e) => mutateCfg((c) => { c.composition.rule_of_thirds = e.target.checked; }, true));
  $('ts-comp-side')?.addEventListener('change', (e) => mutateCfg((c) => { c.composition.subject_side = e.target.value; }, true));
  $('ts-comp-scale')?.addEventListener('input', (e) => {
    $('ts-comp-scale-val').textContent = `${parseFloat(e.target.value).toFixed(2)}×`;
    mutateCfg((c) => { c.composition.subject_scale = parseFloat(e.target.value); });
  });
  $('ts-comp-panx')?.addEventListener('input', (e) => {
    $('ts-comp-panx-val').textContent = parseFloat(e.target.value).toFixed(2);
    mutateCfg((c) => { c.composition.pan_x = parseFloat(e.target.value); });
  });
  $('ts-comp-pany')?.addEventListener('input', (e) => {
    $('ts-comp-pany-val').textContent = parseFloat(e.target.value).toFixed(2);
    mutateCfg((c) => { c.composition.pan_y = parseFloat(e.target.value); });
  });
  $('ts-comp-scrim-dir')?.addEventListener('change', (e) => mutateCfg((c) => { c.composition.scrim_direction = e.target.value; }, true));
  $('ts-comp-scrim')?.addEventListener('input', (e) => {
    $('ts-comp-scrim-val').textContent = `${Math.round(parseFloat(e.target.value) * 100)}%`;
    mutateCfg((c) => { c.composition.negative_space_scrim = parseFloat(e.target.value); });
  });
  $('ts-comp-dof')?.addEventListener('input', (e) => {
    $('ts-comp-dof-val').textContent = e.target.value;
    mutateCfg((c) => { c.composition.depth_of_field_blur = parseFloat(e.target.value); });
  });
  $('ts-comp-border')?.addEventListener('input', (e) => {
    $('ts-comp-border-val').textContent = e.target.value;
    mutateCfg((c) => { c.composition.border_px = parseInt(e.target.value, 10) || 0; });
  });

  // Effects Bindings
  $('ts-fx-autocorrect')?.addEventListener('change', (e) => mutateCfg((c) => { c.enhancement.auto_color_correct = e.target.checked; }, true));
  const bindFx = (id, valId, field, pct = false) => {
    $(id)?.addEventListener('input', (e) => {
      const v = parseFloat(e.target.value);
      $(valId).textContent = pct ? `${Math.round(v * 100)}%` : v.toFixed(2);
      mutateCfg((c) => { c.enhancement[field] = v; });
    });
    $(id)?.addEventListener('change', () => pushHistory(TS.config));
  };
  bindFx('ts-fx-sharp', 'ts-fx-sharp-val', 'sharpen');
  bindFx('ts-fx-con', 'ts-fx-con-val', 'contrast');
  bindFx('ts-fx-sat', 'ts-fx-sat-val', 'saturation');
  bindFx('ts-fx-bri', 'ts-fx-bri-val', 'brightness');
  bindFx('ts-fx-warm', 'ts-fx-warm-val', 'warmth');
  bindFx('ts-fx-light', 'ts-fx-light-val', 'cinematic_lighting', true);
  bindFx('ts-fx-iso', 'ts-fx-iso-val', 'subject_isolation', true);
  bindFx('ts-fx-grade', 'ts-fx-grade-val', 'color_grading', true);
  bindFx('ts-fx-vig', 'ts-fx-vig-val', 'vignette', true);

  // Export Modal
  $('ts-open-export')?.addEventListener('click', () => {
    const sel = $('ts-exp-preset');
    if (sel && TS.config?.canvas_width && TS.config?.canvas_height) {
      const targetVal = `${TS.config.canvas_width}x${TS.config.canvas_height}`;
      const existing = Array.from(sel.options).find((o) => o.value === targetVal && !o.dataset.dynamic);
      let dyn = Array.from(sel.options).find((o) => o.dataset.dynamic === '1');
      if (existing) {
        if (dyn) dyn.remove();
        sel.value = targetVal;
      } else {
        if (!dyn) {
          dyn = document.createElement('option');
          dyn.dataset.dynamic = '1';
          sel.prepend(dyn);
        }
        const ar = formatAspectLabel(TS.config.canvas_width, TS.config.canvas_height, TS.config.aspect_ratio);
        dyn.value = targetVal;
        dyn.textContent = `Sesuai Ukuran Video — ${TS.config.canvas_width} × ${TS.config.canvas_height} (${ar})`;
        sel.value = targetVal;
      }
    }
    $('ts-exp-result')?.classList.add('hidden');
    $('ts-export-modal')?.classList.remove('hidden');
  });
  $('ts-exp-close')?.addEventListener('click', () => $('ts-export-modal')?.classList.add('hidden'));
  $('ts-exp-quality')?.addEventListener('input', (e) => {
    $('ts-exp-q-val').textContent = `${e.target.value}%`;
  });
  $('ts-exp-quick')?.addEventListener('click', () => runExport(false));
  $('ts-exp-saveas')?.addEventListener('click', () => runExport(true));

  // Keyboard shortcuts Ctrl+Z / Ctrl+Y inside Thumbnail Studio
  window.addEventListener('keydown', (ev) => {
    if (!$('view-thumbnail')?.classList.contains('on')) return;
    if (['INPUT', 'TEXTAREA', 'SELECT'].includes(document.activeElement?.tagName)) return;
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'z' && !ev.shiftKey) {
      ev.preventDefault();
      $('ts-undo')?.click();
    } else if ((ev.ctrlKey || ev.metaKey) && (ev.key.toLowerCase() === 'y' || (ev.shiftKey && ev.key.toLowerCase() === 'z'))) {
      ev.preventDefault();
      $('ts-redo')?.click();
    }
  });
}

export async function loadThumbnailStudio() {
  const ok = await ensureInit();
  if (!ok) return;
  applyStageZoom();
  if (TS.selectedVideoId && !TS.currentBundle) {
    await selectClipVideo(TS.selectedVideoId);
  }
}

export async function openThumbnailStudio(clipId) {
  hooks.show?.('thumbnail');
  const ok = await ensureInit();
  if (!ok) return;
  if (clipId) {
    TS.selectedVideoId = clipId;
    if ($('ts-clip-select')) $('ts-clip-select').value = clipId;
    await selectClipVideo(clipId);
  }
  applyStageZoom();
}

bindEvents();
hooks.loadThumbnailStudio = loadThumbnailStudio;
hooks.openThumbnailStudio = openThumbnailStudio;
