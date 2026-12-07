import { $, K, S, api, el, hooks, isWeb, media, toast } from './core.js';

const VS = {
  loaded: false,
  providers: [],
  presets: [],
  profiles: [],
  projectId: null,
  pickedVideo: null,
  pickedBgm: null,
  newSamplePath: null,
  mediaRec: null,
  recChunks: [],
  pollTimer: null,
};

const RUNNING_STATES = new Set(['analyzing', 'scripting', 'synthesizing', 'mixing', 'running']);

function fmtSec(s) {
  const n = Math.max(0, Math.round(Number(s) || 0));
  const m = Math.floor(n / 60);
  const r = n % 60;
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
}

async function uploadRaw(path, fileOrBlob, filename) {
  const res = await fetch(`${S.B.url}${path}?filename=${encodeURIComponent(filename)}`, {
    method: 'POST',
    headers: { 'X-AryoClip-Token': S.B.token, 'X-Klipku-Token': S.B.token },
    body: fileOrBlob,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.detail || `HTTP ${res.status}`);
  return data;
}

async function loadVoiceStudio() {
  try {
    const [provRes, preRes, profRes, projRes, stList] = await Promise.all([
      api('/voice-studio/providers'),
      api('/voice-studio/presets'),
      api('/voice-studio/profiles'),
      api('/voice-studio/projects'),
      api('/caption-styles').catch(() => []),
    ]);
    VS.providers = provRes.providers || [];
    VS.presets = preRes.presets || [];
    VS.profiles = profRes.profiles || [];
    renderPresets();
    renderProviderSelect();
    renderProfileSelect();
    renderProjectList(projRes.projects || []);
    if (!VS.loaded && Array.isArray(stList) && stList.length) {
      const sel = $('vs-style');
      if (sel) {
        sel.replaceChildren();
        for (const s of stList) {
          const opt = el('option', { value: s.id }, s.name);
          if (s.id === 'builtin-karaoke-emas') opt.selected = true;
          sel.append(opt);
        }
      }
    }
    VS.loaded = true;
  } catch (err) {
    toast(err.message || 'Gagal memuat Voice Studio', true);
  }
}

function renderPresets() {
  const sel = $('vs-preset');
  if (!sel) return;
  const cur = sel.value || 'Casual';
  sel.replaceChildren();
  for (const p of VS.presets) {
    const opt = el('option', { value: p.name }, `${p.name} (${p.emotional_tone})`);
    if (p.name === cur) opt.selected = true;
    sel.append(opt);
  }
}

function renderProviderSelect() {
  const sel = $('vs-new-prof-prov');
  if (!sel) return;
  sel.replaceChildren();
  for (const p of VS.providers) {
    const tag = p.supports_cloning ? (p.configured ? 'Cloning Siap' : 'Perlu Konfigurasi') : 'Non-Cloning';
    sel.append(el('option', { value: p.id }, `${p.label} · ${tag}`));
  }
}

function renderProfileSelect() {
  const sel = $('vs-profile-sel');
  if (!sel) return;
  const prev = sel.value;
  sel.replaceChildren();
  sel.append(el('option', { value: '' }, 'Default TTS (Edge-TTS, Non-Cloning)'));
  for (const p of VS.profiles) {
    sel.append(el('option', { value: p.id }, `${p.name} (${p.provider} · skor ${p.quality_score})`));
  }
  if (prev && VS.profiles.some((p) => p.id === prev)) sel.value = prev;
  updateProfileCapHint();
}

function updateProfileCapHint() {
  const hint = $('vs-profile-cap');
  if (!hint) return;
  const pid = $('vs-profile-sel')?.value || '';
  if (!pid) {
    hint.textContent = 'Menggunakan TTS standar (non-cloning). Pilih atau buat Voice Profile untuk Voice Cloning.';
    return;
  }
  const prof = VS.profiles.find((p) => p.id === pid);
  if (!prof) return;
  const cap = VS.providers.find((x) => x.id === prof.provider);
  const cloneStr = cap?.supports_cloning ? 'Voice Cloning Aktif' : 'TTS Standar (Non-Cloning)';
  hint.textContent = `${cloneStr} · ${prof.duration_s}s · Skor kualitas ${prof.quality_score}/100`;
}

function renderProjectList(projects) {
  const sel = $('vs-project-list');
  if (!sel) return;
  const cur = VS.projectId || '';
  sel.replaceChildren(el('option', { value: '' }, 'Project baru…'));
  for (const p of projects) {
    sel.append(el('option', { value: p.id }, `${p.project_name} (${p.status})`));
  }
  if (cur) sel.value = cur;
}

async function ensureProject() {
  if (VS.projectId) {
    await api(`/voice-studio/projects/${VS.projectId}`, {
      method: 'PATCH',
      body: {
        project_name: $('vs-project-name')?.value || undefined,
        voice_profile_id: $('vs-profile-sel')?.value || '',
        narration_style: $('vs-preset')?.value || 'Casual',
        language: $('vs-lang')?.value || 'id',
        bgm_path: typeof VS.pickedBgm === 'string' ? VS.pickedBgm : '',
        bgm_volume: Number($('vs-bgm-vol')?.value || 0.18),
        mute_original: Boolean($('vs-mute-orig')?.checked),
      },
    });
    return VS.projectId;
  }
  if (!VS.pickedVideo) throw new Error('Pilih file video terlebih dahulu');
  let video_path = VS.pickedVideo;
  if (isWeb && typeof video_path !== 'string') {
    const fd = new FormData();
    fd.append('file', video_path);
    const res = await fetch('/api/web-upload/video', { method: 'POST', body: fd });
    if (!res.ok) throw new Error('Gagal mengunggah video');
    video_path = (await res.json()).path;
    VS.pickedVideo = video_path;
  }
  const res = await api('/voice-studio/projects', {
    method: 'POST',
    body: {
      video_path,
      project_name: $('vs-project-name')?.value || '',
      voice_profile_id: $('vs-profile-sel')?.value || null,
      narration_style: $('vs-preset')?.value || 'Casual',
      language: $('vs-lang')?.value || 'id',
      mode: 'assisted',
      bgm_path: typeof VS.pickedBgm === 'string' ? VS.pickedBgm : '',
      bgm_volume: Number($('vs-bgm-vol')?.value || 0.18),
      mute_original: Boolean($('vs-mute-orig')?.checked),
    },
  });
  VS.projectId = res.project.id;
  renderFullProject(res);
  return VS.projectId;
}

function renderFullProject(full) {
  const proj = full.project;
  VS.projectId = proj.id;
  if ($('vs-project-name')) $('vs-project-name').value = proj.project_name || '';
  if ($('vs-lang')) $('vs-lang').value = proj.language || 'id';
  if ($('vs-preset')) $('vs-preset').value = proj.narration_style || 'Casual';
  if ($('vs-profile-sel')) $('vs-profile-sel').value = proj.voice_profile_id || '';
  if ($('vs-mute-orig')) $('vs-mute-orig').checked = Boolean(proj.mute_original);
  if ($('vs-bgm-vol')) $('vs-bgm-vol').value = String(proj.bgm_volume ?? 0.18);
  updateProfileCapHint();

  const badge = $('vs-proj-badge');
  if (badge) {
    badge.textContent = proj.status;
    badge.className = 'vs-badge ' + (proj.status === 'done' ? 'ok' : proj.status === 'error' ? 'bad' : '');
  }
  if ($('vs-prog-stage')) $('vs-prog-stage').textContent = proj.status.toUpperCase();
  if ($('vs-prog-pct')) $('vs-prog-pct').textContent = `${Math.round(proj.progress_pct || 0)}%`;
  if ($('vs-prog-bar')) $('vs-prog-bar').style.width = `${Math.min(100, Math.max(0, proj.progress_pct || 0))}%`;
  if ($('vs-prog-detail')) {
    $('vs-prog-detail').textContent = proj.error ? `Error: ${proj.error}` : (proj.progress_detail || '');
  }
  $('vs-cancel-btn')?.classList.toggle('hidden', !RUNNING_STATES.has(proj.status));

  renderAnalysis(proj.analysis_data || {});
  renderTimeline(full.segments || [], proj.analysis_data?.scenes || []);
  renderSegments(full.segments || []);
  renderExports(full.exports || []);

  if (RUNNING_STATES.has(proj.status)) {
    schedulePoll();
  }
}

function renderAnalysis(adata) {
  const noteEl = $('vs-analysis-note');
  const listEl = $('vs-analysis-list');
  if (!listEl) return;
  const scenes = adata.scenes || [];
  if (noteEl) {
    noteEl.textContent = scenes.length
      ? `${adata.note || 'Analisis selesai'} · ${scenes.length} scene (${adata.metadata?.duration_s || 0}s)`
      : 'Belum ada hasil analisis scene.';
  }
  listEl.replaceChildren();
  for (const sc of scenes) {
    const conf = Math.round((sc.confidence_score || 0) * 100);
    const objs = (sc.key_objects || []).join(', ');
    listEl.append(
      el('div', { class: 'vs-seg-card' },
        el('div', { class: 'row between' },
          el('strong', {}, `Scene ${sc.index + 1} · ${fmtSec(sc.start_time)}–${fmtSec(sc.end_time)}`),
          el('span', { class: 'vs-badge' }, `Conf ${conf}%`),
        ),
        el('div', { style: 'font-size:12px' }, sc.scene_description || ''),
        objs ? el('div', { class: 'hint' }, `Objek: ${objs}`) : null,
      ),
    );
  }
}

function renderTimeline(segments, scenes) {
  const tl = $('vs-timeline');
  const info = $('vs-tl-info');
  if (!tl) return;
  tl.replaceChildren();
  const items = segments.length ? segments : scenes;
  if (!items.length) {
    tl.append(el('span', { class: 'hint' }, 'Belum ada scene/segmen pada timeline.'));
    if (info) info.textContent = '';
    return;
  }
  if (info) info.textContent = `${items.length} segmen`;
  items.forEach((it, idx) => {
    const st = it.sync_status || '';
    const chip = el('div', {
      class: `vs-tl-seg ${st}`,
      onclick: () => {
        const v = $('vs-video');
        if (v && Number.isFinite(it.start_time)) {
          v.currentTime = it.start_time;
          v.play().catch(() => {});
        }
      },
    },
      el('strong', {}, `#${idx + 1} ${fmtSec(it.start_time)}–${fmtSec(it.end_time)}`),
      el('span', { class: 'hint', style: 'white-space:nowrap;overflow:hidden;text-overflow:ellipsis' },
        it.narration_text || it.scene_description || ''),
    );
    tl.append(chip);
  });
}

function renderSegments(segments) {
  const list = $('vs-segments-list');
  if (!list) return;
  list.replaceChildren();
  if (!segments.length) {
    list.append(el('p', { class: 'hint' }, 'Belum ada segmen naskah.'));
    return;
  }
  for (const seg of segments) {
    const statusCls = seg.sync_status === 'synced' ? 'ok' : (seg.sync_status === 'warning' || seg.generation_status === 'error' ? 'bad' : 'warn');
    const ta = el('textarea', { rows: '3', style: 'width:100%;font-size:12px' });
    ta.value = seg.narration_text || '';
    ta.addEventListener('change', async () => {
      try {
        await api(`/voice-studio/segments/${seg.id}`, {
          method: 'PATCH',
          body: { narration_text: ta.value },
        });
        toast(`Segmen #${seg.segment_index + 1} disimpan`);
      } catch (err) {
        toast(err.message, true);
      }
    });

    const regenBtn = el('button', {
      class: 'ghost xs',
      type: 'button',
      onclick: async () => {
        regenBtn.disabled = true;
        regenBtn.textContent = 'Generating…';
        try {
          await api(`/voice-studio/segments/${seg.id}`, {
            method: 'PATCH',
            body: { narration_text: ta.value },
          });
          await api(`/voice-studio/segments/${seg.id}/regenerate`, { method: 'POST' });
          await refreshCurrentProject();
          toast(`Segmen #${seg.segment_index + 1} selesai di-regenerate`);
        } catch (err) {
          toast(err.message, true);
        } finally {
          regenBtn.disabled = false;
          regenBtn.textContent = 'Regenerate';
        }
      },
    }, 'Regenerate');

    const playBtn = seg.audio_url
      ? el('button', {
          class: 'ghost xs',
          type: 'button',
          onclick: () => {
            const au = $('vs-mix-audio');
            if (au) { au.src = media(seg.audio_url); au.play().catch(() => {}); }
          },
        }, 'Play')
      : null;

    list.append(
      el('div', { class: 'vs-seg-card' },
        el('div', { class: 'row between' },
          el('strong', { style: 'font-size:12px' }, `#${seg.segment_index + 1} · ${fmtSec(seg.start_time)}–${fmtSec(seg.end_time)}`),
          el('span', { class: `vs-badge ${statusCls}` }, `${seg.sync_status || seg.generation_status}${seg.audio_duration ? ` (${seg.audio_duration}s)` : ''}`),
        ),
        ta,
        el('div', { class: 'row between' },
          el('span', { class: 'hint' }, `Tone: ${seg.emotion || 'neutral'} · Speed: ${seg.effective_speed || 1}x`),
          el('div', { class: 'row' }, playBtn, regenBtn),
        ),
      ),
    );
  }
}

function renderExports(exportsList) {
  const box = $('vs-export-box');
  if (!box) return;
  const latest = (exportsList || [])[0];
  if (!latest || !latest.video_url) {
    box.classList.add('hidden');
    return;
  }
  box.classList.remove('hidden');
  const vurl = media(latest.video_url);
  if ($('vs-export-video')) $('vs-export-video').src = vurl;
  if ($('vs-dl-mp4')) $('vs-dl-mp4').href = vurl;
  if ($('vs-dl-srt') && latest.srt_url) $('vs-dl-srt').href = media(latest.srt_url);
}

async function refreshCurrentProject() {
  if (!VS.projectId) return;
  const full = await api(`/voice-studio/projects/${VS.projectId}`);
  renderFullProject(full);
}

function schedulePoll() {
  clearTimeout(VS.pollTimer);
  VS.pollTimer = setTimeout(async () => {
    try {
      await refreshCurrentProject();
    } catch { /* abaikan */ }
  }, 1500);
}

// --- Event Listeners ---
$('vs-pick-video')?.addEventListener('click', async () => {
  const f = await K.pickVideo();
  if (!f) return;
  VS.pickedVideo = f;
  VS.projectId = null;
  const name = typeof f === 'string' ? f.split(/[/\\]/).pop() : f.name;
  if ($('vs-video-name')) $('vs-video-name').textContent = name || 'Video dipilih';
  const v = $('vs-video');
  if (v) {
    v.src = typeof f === 'string' ? media(`/local-media?path=${encodeURIComponent(f)}`) : URL.createObjectURL(f);
  }
});

$('vs-pick-bgm')?.addEventListener('click', async () => {
  const f = await K.pickAudio();
  if (!f) return;
  VS.pickedBgm = f;
  const name = typeof f === 'string' ? f.split(/[/\\]/).pop() : f.name;
  if ($('vs-bgm-name')) $('vs-bgm-name').textContent = name || 'BGM dipilih';
  $('vs-clear-bgm')?.classList.remove('hidden');
});

$('vs-clear-bgm')?.addEventListener('click', () => {
  VS.pickedBgm = null;
  if ($('vs-bgm-name')) $('vs-bgm-name').textContent = 'Tanpa BGM';
  $('vs-clear-bgm')?.classList.add('hidden');
});

$('vs-project-list')?.addEventListener('change', async (e) => {
  const pid = e.target.value;
  if (!pid) {
    VS.projectId = null;
    return;
  }
  VS.projectId = pid;
  await refreshCurrentProject();
});

$('vs-new-proj-btn')?.addEventListener('click', () => {
  VS.projectId = null;
  VS.pickedVideo = null;
  if ($('vs-project-list')) $('vs-project-list').value = '';
  if ($('vs-video-name')) $('vs-video-name').textContent = 'Belum ada video dipilih';
  if ($('vs-project-name')) $('vs-project-name').value = '';
  renderAnalysis({});
  renderTimeline([], []);
  renderSegments([]);
  renderExports([]);
});

$('vs-profile-sel')?.addEventListener('change', updateProfileCapHint);

$('vs-toggle-new-prof')?.addEventListener('click', () => {
  $('vs-new-prof-box')?.classList.toggle('hidden');
});

$('vs-new-prof-pick')?.addEventListener('click', async () => {
  const f = await K.pickAudio();
  if (!f) return;
  const prov = $('vs-new-prof-prov')?.value || 'edge-tts';
  try {
    let res;
    if (typeof f === 'string') {
      res = await api('/voice-studio/profiles/validate', { method: 'POST', body: { file_path: f, provider: prov } });
    } else {
      res = await uploadRaw(`/voice-studio/profiles/upload-sample`, f, f.name);
    }
    VS.newSamplePath = res.sample_path;
    const qr = res.quality_report || {};
    if ($('vs-new-prof-file')) $('vs-new-prof-file').textContent = res.sample_path.split(/[/\\]/).pop();
    if ($('vs-new-prof-quality')) {
      const warns = (qr.warnings || []).join(' ');
      $('vs-new-prof-quality').textContent = `Skor kualitas: ${qr.quality_score}/100 (${qr.duration_s}s, ${qr.mean_db} dB). ${warns}`;
    }
  } catch (err) {
    toast(err.message || 'Sampel suara tidak valid', true);
  }
});

$('vs-new-prof-rec')?.addEventListener('click', async () => {
  const btn = $('vs-new-prof-rec');
  if (VS.mediaRec && VS.mediaRec.state === 'recording') {
    VS.mediaRec.stop();
    btn.textContent = 'Rekam Mic';
    return;
  }
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    VS.recChunks = [];
    const mr = new MediaRecorder(stream);
    mr.ondataavailable = (ev) => { if (ev.data.size > 0) VS.recChunks.push(ev.data); };
    mr.onstop = async () => {
      stream.getTracks().forEach((t) => t.stop());
      const blob = new Blob(VS.recChunks, { type: 'audio/webm' });
      try {
        const res = await uploadRaw('/voice-studio/profiles/upload-sample', blob, 'recording.webm');
        VS.newSamplePath = res.sample_path;
        const qr = res.quality_report || {};
        if ($('vs-new-prof-file')) $('vs-new-prof-file').textContent = 'Rekaman Mic (WAV)';
        if ($('vs-new-prof-quality')) {
          $('vs-new-prof-quality').textContent = `Skor kualitas: ${qr.quality_score}/100 (${qr.duration_s}s). ${(qr.warnings || []).join(' ')}`;
        }
        toast('Rekaman suara siap digunakan');
      } catch (err) {
        toast(err.message, true);
      }
    };
    VS.mediaRec = mr;
    mr.start();
    btn.textContent = 'Stop Rekam';
    toast('Merekam mikrofon… klik Stop Rekam setelah selesai (minimal 3 detik)');
  } catch (err) {
    toast('Gagal mengakses mikrofon: ' + (err.message || err), true);
  }
});

$('vs-save-prof-btn')?.addEventListener('click', async () => {
  const name = ($('vs-new-prof-name')?.value || '').trim();
  const provider = $('vs-new-prof-prov')?.value || 'edge-tts';
  const language = $('vs-lang')?.value || 'id';
  const consent = Boolean($('vs-new-prof-consent')?.checked);
  if (!VS.newSamplePath) return toast('Upload atau rekam sampel suara dulu', true);
  try {
    const res = await api('/voice-studio/profiles', {
      method: 'POST',
      body: { name, sample_path: VS.newSamplePath, provider, language, consent_confirmed: consent },
    });
    VS.profiles.unshift(res.profile);
    renderProfileSelect();
    $('vs-profile-sel').value = res.profile.id;
    updateProfileCapHint();
    $('vs-new-prof-box')?.classList.add('hidden');
    toast(`Profil suara "${res.profile.name}" disimpan!`);
  } catch (err) {
    toast(err.message, true);
  }
});

$('vs-prof-sample-btn')?.addEventListener('click', () => {
  const pid = $('vs-profile-sel')?.value;
  if (!pid) return toast('Pilih profil suara terlebih dahulu', true);
  const au = $('vs-prof-audio');
  if (au) {
    au.src = media(`/voice-studio/profiles/${pid}/sample`);
    au.classList.remove('hidden');
    au.play().catch(() => {});
  }
});

$('vs-prof-test-btn')?.addEventListener('click', async () => {
  const pid = $('vs-profile-sel')?.value;
  if (!pid) return toast('Pilih profil suara terlebih dahulu', true);
  try {
    const res = await api(`/voice-studio/profiles/${pid}/test`, { method: 'POST', body: { language: $('vs-lang')?.value || 'id' } });
    const au = $('vs-prof-audio');
    if (au) {
      au.src = media(res.audio_url);
      au.classList.remove('hidden');
      au.play().catch(() => {});
    }
    toast(res.cloning_active ? 'Uji suara (Cloning aktif) diputar' : 'Uji suara (TTS standar) diputar');
  } catch (err) {
    toast(err.message, true);
  }
});

$('vs-prof-rename-btn')?.addEventListener('click', async () => {
  const pid = $('vs-profile-sel')?.value;
  if (!pid) return toast('Pilih profil suara terlebih dahulu', true);
  const next = window.prompt('Nama baru profil suara:');
  if (!next) return;
  try {
    await api(`/voice-studio/profiles/${pid}`, { method: 'PATCH', body: { name: next } });
    await loadVoiceStudio();
    toast('Nama profil diperbarui');
  } catch (err) {
    toast(err.message, true);
  }
});

$('vs-prof-del-btn')?.addEventListener('click', async () => {
  const pid = $('vs-profile-sel')?.value;
  if (!pid) return toast('Pilih profil suara terlebih dahulu', true);
  if (!window.confirm('Hapus profil suara beserta file sampelnya?')) return;
  try {
    await api(`/voice-studio/profiles/${pid}?delete_file=true`, { method: 'DELETE' });
    await loadVoiceStudio();
    toast('Profil suara dihapus');
  } catch (err) {
    toast(err.message, true);
  }
});

// Pipeline Actions
$('vs-analyze-btn')?.addEventListener('click', async () => {
  try {
    const pid = await ensureProject();
    await api(`/voice-studio/projects/${pid}/analyze`, {
      method: 'POST',
      body: { topic_hint: $('vs-topic-hint')?.value || '', force: false },
    });
    await refreshCurrentProject();
    schedulePoll();
  } catch (err) {
    toast(err.message, true);
  }
});

async function runMakeScript() {
  try {
    const pid = await ensureProject();
    const res = await api(`/voice-studio/projects/${pid}/script`, {
      method: 'POST',
      body: { niche: $('vs-topic-hint')?.value || '' },
    });
    renderFullProject(res);
    toast('Naskah AI per scene berhasil dibuat!');
  } catch (err) {
    toast(err.message, true);
  }
}

$('vs-script-btn')?.addEventListener('click', runMakeScript);
$('vs-regen-script-btn')?.addEventListener('click', runMakeScript);

$('vs-synth-btn')?.addEventListener('click', async () => {
  try {
    const pid = await ensureProject();
    await api(`/voice-studio/projects/${pid}/synthesize?only_pending=false`, { method: 'POST' });
    await refreshCurrentProject();
    schedulePoll();
  } catch (err) {
    toast(err.message, true);
  }
});

$('vs-preview-mix-btn')?.addEventListener('click', async () => {
  try {
    const pid = await ensureProject();
    const res = await api(`/voice-studio/projects/${pid}/preview-audio`, { method: 'POST' });
    const au = $('vs-mix-audio');
    if (au) {
      au.src = media(res.audio_url);
      au.play().catch(() => {});
    }
    toast('Preview mixed audio siap diputar');
  } catch (err) {
    toast(err.message, true);
  }
});

$('vs-export-btn')?.addEventListener('click', async () => {
  try {
    const pid = await ensureProject();
    await api(`/voice-studio/projects/${pid}/export`, {
      method: 'POST',
      body: { aspect: $('vs-aspect')?.value || '16:9', style_id: $('vs-style')?.value || null },
    });
    await refreshCurrentProject();
    schedulePoll();
  } catch (err) {
    toast(err.message, true);
  }
});

$('vs-auto-btn')?.addEventListener('click', async () => {
  try {
    const pid = await ensureProject();
    await api(`/voice-studio/projects/${pid}/run-auto`, {
      method: 'POST',
      body: {
        topic_hint: $('vs-topic-hint')?.value || '',
        niche: $('vs-topic-hint')?.value || '',
        aspect: $('vs-aspect')?.value || '16:9',
        style_id: $('vs-style')?.value || null,
      },
    });
    await refreshCurrentProject();
    schedulePoll();
  } catch (err) {
    toast(err.message, true);
  }
});

$('vs-cancel-btn')?.addEventListener('click', async () => {
  if (!VS.projectId) return;
  await api(`/voice-studio/projects/${VS.projectId}/cancel`, { method: 'POST' });
  await refreshCurrentProject();
});

hooks.loadVoiceStudio = loadVoiceStudio;
