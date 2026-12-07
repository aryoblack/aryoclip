import {
  $, FORMAT_LABEL, K, RUNNING, S, STAGES, STAGE_LABEL,
  api, clipSegs, el, fmtDur, fmtElapsed, hooks, isWeb, media, overallPct, toast,
} from './core.js';

let renderTimer = null;
function scheduleRender() {
  clearTimeout(renderTimer);
  renderTimer = setTimeout(renderSession, 250);
}

function tickTime() {
  if (!S.RUN.start) { $('p-time').textContent = ''; return; }
  const end = S.RUN.end || Date.now() / 1000;
  $('p-time').textContent = `${RUNNING.includes(S.RUN.stage) ? 'Berjalan' : 'Waktu'} ${fmtElapsed(end - S.RUN.start)}`;
}

function drawProgress(session) {
  const stage = S.RUN.stage || (session && session.stage) || 'queued';
  const running = RUNNING.includes(stage);
  const box = $('progress');
  box.classList.toggle('done', stage === 'done');
  box.classList.toggle('error', stage === 'error');
  box.classList.toggle('cancelled', stage === 'cancelled');
  box.classList.toggle('compact', stage === 'done');
  const total = stage === 'done' ? 100 : overallPct(stage, S.RUN.pct);
  $('p-pct').textContent = running || stage === 'done' ? `${Math.floor(total)}%` : STAGE_LABEL[stage];
  $('bar-fill').style.width = `${total}%`;
  if (S.ACTIVE_ID && S.ACTIVE_ID === S.current && running) {
    $('aj-pct').textContent = `${Math.floor(total)}%`;
    $('aj-bar').style.width = `${total}%`;
  }
  let label = STAGE_LABEL[stage] || stage;
  if (running && STAGES.includes(stage)) label = `${label} · ${Math.floor(S.RUN.pct || 0)}%`;
  if (stage === 'done' && session) {
    const ok = session.clips.filter((c) => c.status === 'done').length;
    label = `${ok} klip selesai`;
  }
  if (!running && stage !== 'done') $('p-pct').textContent = '';
  $('p-stage').textContent = label;
  $('p-detail').textContent = running ? S.RUN.detail : '';
  const idx = STAGES.indexOf(stage);
  $('steps').querySelectorAll('li').forEach((li, i) => {
    li.classList.toggle('on', i === idx);
    li.classList.toggle('done', idx > i || stage === 'done');
  });
  $('s-cancel').classList.toggle('hidden', !running);
  $('s-retry').classList.toggle('hidden', !['error', 'cancelled'].includes(stage));
  tickTime();
}

function onEvent(e) {
  if (e.kind === 'log') {
    const pre = $('s-log');
    pre.textContent += e.text + '\n';
    pre.scrollTop = pre.scrollHeight;
    return;
  }
  if (e.kind === 'stage') {
    if (RUNNING.includes(e.stage) && (!S.RUN.start || ['done', 'error', 'cancelled'].includes(S.RUN.stage))) S.RUN.start = e.ts;
    S.RUN.stage = e.stage;
    if (!RUNNING.includes(e.stage)) S.RUN.end = e.ts;
    else S.RUN.end = null;
    S.RUN.pct = 0;
    S.RUN.detail = '';
    drawProgress();
    scheduleRender();
    return;
  }
  if (e.kind === 'progress') {
    if (!S.RUN.start) S.RUN.start = e.ts;
    S.RUN.stage = e.stage;
    S.RUN.pct = e.pct;
    S.RUN.detail = e.detail || '';
    drawProgress();
    return;
  }
  scheduleRender();
}

function trackNote(c) {
  const tags = [];
  const segs = clipSegs(c);
  if (segs.length) tags.push(`✂️ Kompilasi ${segs.length} potongan`);
  if (c.heat_score >= 55) tags.push(`🔥 Most Replayed ${c.heat_score}%`);
  if (c.hook_clip_on) tags.push('⚡ Hook 5 dtk');
  if (c.format === 'gaming916') {
    try {
      const gc = JSON.parse(c.gaming_crop || '{}');
      if (gc.mode === 'manual') {
        tags.push('Crop manual');
        return tags.join(' · ');
      }
    } catch { /* abaikan */ }
  }
  const t = c.tracking;
  if (t && c.face_tracking) {
    if (c.format === 'gaming916') tags.push(t.facecam ? 'Facecam ketemu' : 'Facecam tengah');
    else if (['face916', 'square'].includes(c.format)) {
      if (t.face_shots < t.shots) tags.push(`${t.shots - t.face_shots} shot tanpa wajah`);
      if (c.format === 'face916' && t.dual_shots) tags.push(`${t.dual_shots} shot 2 orang`);
    }
  }
  return tags.join(' · ');
}

async function rerenderClip(c) {
  try {
    await api(`/clips/${c.id}/render`, { method: 'POST' });
    toast(`Klip #${c.rank} masuk antrian render.`);
    scheduleRender();
  } catch (e) { toast(e.message, true); }
}

function clipCard(c, running) {
  const shape = c.format === 'square' ? ' square' : c.format === 'landscape' ? ' landscape' : '';
  const ver = encodeURIComponent(c.updated_at);
  let inner;
  if (c.status === 'done') {
    inner = el('video', {
      src: `${media(`/clips/${c.id}/video`)}&v=${ver}`, controls: true, preload: 'metadata',
      poster: c.thumb_path ? `${media(`/clips/${c.id}/thumb`)}&v=${ver}` : null,
    });
  } else {
    const txt = c.status === 'failed' ? 'Render gagal' : c.status === 'rendering' ? 'Sedang render…'
      : c.status === 'tracking' ? 'Mencari wajah…' : c.status === 'cancelled' ? 'Dibatalkan' : 'Menunggu giliran';
    inner = el('div', { class: 'ph' }, el('span', { class: c.status === 'failed' ? 'state-err' : '' }, txt),
      c.status === 'failed' && c.error ? el('span', { class: 'sub' }, c.error.slice(0, 140)) : null);
  }
  const segs = clipSegs(c);
  const dur = segs.length ? segs.reduce((a, x) => a + (Number(x.e) - Number(x.s)), 0) : (c.end_s - c.start_s);
  const metaTxt = segs.length
    ? `${Math.round(dur)} dtk · ${segs.length} potongan · ${FORMAT_LABEL[c.format]}`
    : `${Math.round(dur)} dtk · ${FORMAT_LABEL[c.format]} · mulai ${fmtDur(c.start_s)}`;
  const note = trackNote(c);
  return el('article', { class: `clip ${c.status}` },
    el('div', { class: `media${shape}` }, inner,
      el('span', { class: 'rank' }, `#${c.rank}`),
      el('span', { class: 'score', title: `Hook ${c.score_hook} · Flow ${c.score_flow} · Value ${c.score_value}` }, String(c.score_total))),
    el('div', { class: 'title', title: c.reason || '' }, c.hook_title),
    el('div', { class: 'meta' }, metaTxt),
    note ? el('div', { class: 'sub' }, note) : null,
    el('div', { class: 'actions' },
      el('button', { class: 'primary sm', disabled: running, onclick: () => hooks.openEditor(c.id) }, 'Edit'),
      el('button', { class: 'ghost sm', disabled: running, onclick: () => hooks.openThumbnailStudio?.(c.id) }, 'AI Thumbnail'),
      c.output_path && isWeb ? el('a', { class: 'ghost sm', href: media(`/clips/${c.id}/video`), download: c.output_path.split('/').pop() }, 'Unduh MP4') : null,
      c.output_path && !isWeb ? el('button', { class: 'ghost sm', onclick: () => K.showItem(c.output_path) }, 'Tampilkan file') : null,
      c.social_caption ? el('button', { class: 'ghost sm', onclick: async () => {
        try { await navigator.clipboard.writeText(c.social_caption); toast('Caption sosmed disalin.'); } catch { toast('Gagal menyalin.', true); }
      } }, 'Salin caption') : null,
      c.status === 'done' ? el('button', { class: 'ghost sm', onclick: () => hooks.openYoutubeModal?.(c) }, 'Upload YouTube') : null,
      c.status === 'failed' ? el('button', { class: 'ghost sm', disabled: running, onclick: () => rerenderClip(c) }, 'Render ulang') : null));
}

export async function renderSession() {
  if (!S.current) return;
  let s;
  try { s = await api(`/sessions/${S.current}`); } catch (e) { return toast(e.message, true); }
  if (!S.RUN.stage || !RUNNING.includes(S.RUN.stage)) S.RUN.stage = s.stage;
  $('s-title').textContent = s.title || s.source_url || 'Sesi';
  $('s-title').title = s.title || s.source_url || '';
  $('s-meta').textContent = [s.width && `${s.width}×${s.height}`, s.duration_s && fmtDur(s.duration_s),
    s.created_at && s.created_at.replace('T', ' ').slice(0, 16)].filter(Boolean).join(' · ');
  const running = RUNNING.includes(s.stage);
  $('s-render').disabled = running || !s.clips.length;
  $('s-folder').dataset.path = s.result_dir;
  drawProgress(s);
  const err = $('s-error');
  const failed = s.clips.filter((c) => c.status === 'failed').length;
  const msg = s.stage === 'error' ? s.error : (s.stage === 'done' && failed ? `${failed} klip gagal dirender. Buka kartunya untuk detail, lalu render ulang.` : '');
  err.classList.toggle('hidden', !msg);
  err.textContent = msg || '';

  const g = $('gallery');
  const playing = [...g.querySelectorAll('video')].some((v) => !v.paused);
  if (playing && !running) return;
  g.innerHTML = '';
  if (!s.clips.length) {
    if (!running) g.append(el('div', { class: 'empty' }, el('p', {}, s.stage === 'error' ? 'Belum ada klip karena proses berhenti sebelum AI memilih momen.' : 'Belum ada klip.')));
    return;
  }
  for (const c of s.clips) g.append(clipCard(c, running));
}

export async function openSession(id) {
  S.current = id;
  Object.assign(S.RUN, { start: null, stage: null, pct: 0, detail: '' });
  hooks.show('session');
  $('gallery').innerHTML = '';
  $('s-log').textContent = '';
  await renderSession();
  if (S.es) S.es.close();
  S.es = new EventSource(media(`/sessions/${id}/events`));
  S.es.onmessage = (m) => onEvent(JSON.parse(m.data));
  S.es.onerror = () => {
    // Sinkronkan ulang status bila SSE terputus sementara
    if (S.current === id) setTimeout(() => { if (S.current === id) renderSession(); }, 2500);
  };
  clearInterval(S.RUN.timer);
  S.RUN.timer = setInterval(tickTime, 1000);
}

function statusChip(s) {
  if (s.stage === 'done') return el('span', { class: 'chip ok' }, `${s.done_count} klip`);
  if (s.stage === 'error') return el('span', { class: 'chip bad' }, 'Gagal');
  if (s.stage === 'cancelled') return el('span', { class: 'chip' }, 'Dibatalkan');
  return el('span', { class: 'chip run' }, STAGE_LABEL[s.stage] || 'Proses');
}

let _histSessions = [];
let _histBound = false;

function renderHistoryItems() {
  const box = $('history-list');
  if (!box) return;
  box.innerHTML = '';
  const q = ($('hist-search')?.value || '').trim().toLowerCase();
  const statusF = $('hist-filter')?.value || 'all';
  const sortBy = $('hist-sort')?.value || 'newest';

  let list = _histSessions.filter((s) => {
    const title = (s.title || s.source_url || s.source_path || '').toLowerCase();
    if (q && !title.includes(q)) return false;
    if (statusF === 'done' && s.stage !== 'done') return false;
    if (statusF === 'error' && s.stage !== 'error' && s.stage !== 'cancelled') return false;
    if (statusF === 'running' && (s.stage === 'done' || s.stage === 'error' || s.stage === 'cancelled')) return false;
    return true;
  });

  list = [...list].sort((a, b) => {
    if (sortBy === 'oldest') return (a.created_at || '').localeCompare(b.created_at || '');
    if (sortBy === 'name') return (a.title || '').localeCompare(b.title || '');
    if (sortBy === 'clips') return (b.done_count || 0) - (a.done_count || 0);
    return (b.created_at || '').localeCompare(a.created_at || '');
  });

  if (!list.length) {
    box.append(el('div', { class: 'empty' }, el('p', {}, _histSessions.length ? 'Tidak ada proyek yang cocok dengan filter.' : 'Belum ada proyek. Mulai dari AI Clip Studio.')));
    return;
  }

  for (const s of list) {
    const img = s.cover_clip
      ? el('img', { class: 'thumb', src: media(`/clips/${s.cover_clip}/thumb`), alt: '', loading: 'lazy' })
      : el('div', { class: 'thumb' });
    const del = el('button', {
      class: 'ghost sm', 'aria-label': 'Hapus sesi',
      onclick: async (ev) => {
        ev.stopPropagation();
        if (!confirm('Hapus sesi ini dari History? File klip yang sudah jadi tetap ada di folder hasil.')) return;
        await api(`/sessions/${s.id}`, { method: 'DELETE' });
        loadHistory();
      },
    }, 'Hapus');
    const when = new Date(s.created_at).toLocaleString('id-ID', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
    box.append(el('div', {
      class: 'item', role: 'button', tabindex: '0', onclick: () => openSession(s.id),
      onkeydown: (ev) => { if (ev.key === 'Enter') openSession(s.id); },
    },
    img,
    el('div', { class: 'meta' },
      el('div', { class: 't clamp1' }, s.title || s.source_url || s.source_path || 'Tanpa judul'),
      el('div', { class: 'hint' }, [when, s.duration_s ? `video ${fmtDur(s.duration_s)}` : null].filter(Boolean).join(' · '))),
    el('div', { class: 'item-foot' }, statusChip(s), del)));
  }
}

export async function loadHistory() {
  if (!_histBound) {
    _histBound = true;
    $('hist-search')?.addEventListener('input', renderHistoryItems);
    $('hist-filter')?.addEventListener('change', renderHistoryItems);
    $('hist-sort')?.addEventListener('change', renderHistoryItems);
    $('hist-view-grid')?.addEventListener('click', () => {
      $('history-list')?.classList.add('proj-grid');
      $('hist-view-grid')?.classList.add('on');
      $('hist-view-list')?.classList.remove('on');
    });
    $('hist-view-list')?.addEventListener('click', () => {
      $('history-list')?.classList.remove('proj-grid');
      $('hist-view-list')?.classList.add('on');
      $('hist-view-grid')?.classList.remove('on');
    });
  }
  const box = $('history-list');
  box.innerHTML = '';
  let r;
  try { r = await api('/sessions'); } catch (e) { return toast(e.message, true); }
  _histSessions = r.sessions || [];
  renderHistoryItems();
}

$('back').onclick = () => hooks.show('history');
$('s-folder').onclick = () => K.openPath($('s-folder').dataset.path);
$('s-cancel').onclick = async () => { await api(`/sessions/${S.current}/cancel`, { method: 'POST' }); toast('Membatalkan…'); };
$('s-retry').onclick = async () => {
  try { await api(`/sessions/${S.current}/retry`, { method: 'POST' }); S.RUN.start = null; scheduleRender(); hooks.pollActive(); } catch (e) { toast(e.message, true); }
};
$('s-render').onclick = async () => {
  try { await api(`/sessions/${S.current}/render-all`, { method: 'POST' }); S.RUN.start = null; scheduleRender(); hooks.pollActive(); } catch (e) { toast(e.message, true); }
};

hooks.openSession = openSession;
hooks.loadHistory = loadHistory;
