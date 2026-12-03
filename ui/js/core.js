// AryoClip UI - state bersama, helper DOM, dan wrapper API.
export const $ = (id) => document.getElementById(id);
const nativeBridge = window.aryoclip || window.klipku;
export const isWeb = !nativeBridge;

function pickBrowserFile(accept) {
  return new Promise((resolve) => {
    const input = el('input', { type: 'file', accept });
    input.onchange = () => resolve(input.files[0]);
    input.oncancel = () => resolve(null);
    input.click();
  });
}

export const K = nativeBridge || {
  backendInfo: async () => {
    const res = await fetch('/web-info');
    if (!res.ok) throw new Error('Mesin web gagal dihubungi.');
    return res.json();
  },
  openExternal: (url) => window.open(url, '_blank', 'noopener,noreferrer'),
  pickVideo: () => pickBrowserFile('.mp4,.mov,.mkv,.webm,.m4v,.avi'),
  pickImage: () => pickBrowserFile('.png,.jpg,.jpeg,.webp'),
  pickAudio: () => pickBrowserFile('.mp3,.wav,.m4a,.aac,.ogg'),
  pathForFile: (file) => file,
};

export const CREATOR = {
  youtubeHandle: '@aryocoding',
  youtubeUrl: 'https://www.youtube.com/@aryocoding?sub_confirmation=1',
  saweriaUrl: 'https://saweria.co/aryocoding',
};

export const FORMAT_LABEL = {
  face916: 'Face 9:16', gaming916: 'Gaming', blurbg916: 'Blur BG', square: 'Square', landscape: 'Landscape',
};
export const FORMAT_SIZES = {
  vertical: [[720, 1280], [1080, 1920], [1440, 2560], [2160, 3840]],
  square: [[720, 720], [1080, 1080], [1440, 1440], [2160, 2160]],
  landscape: [[1280, 720], [1920, 1080], [2560, 1440], [3840, 2160]],
};
export const STAGES = ['fetch', 'transcribe', 'detect', 'render'];
export const STAGE_LABEL = {
  queued: 'Menunggu antrian', fetch: 'Ambil video', transcribe: 'Transkrip',
  detect: 'Cari momen', render: 'Render', done: 'Selesai', error: 'Gagal', cancelled: 'Dibatalkan',
};
export const WEIGHT = { fetch: 0.15, transcribe: 0.30, detect: 0.10, render: 0.45 };
export const RUNNING = ['queued', 'fetch', 'transcribe', 'detect', 'render'];

// State global bersama antar-modul
export const S = {
  B: null,
  APP_VERSION: '',
  filePath: null,
  submitting: false,
  current: null,
  es: null,
  settingsCache: null,
  ready: { ok: false, missing: [] },
  createStyleId: null,
  ACTIVE_ID: null,
  STYLES: [],
  FONTS: [],
  RUN: { start: null, stage: null, pct: 0, detail: '', timer: null },
  ED: {
    clip: null, words: [], overrides: {}, styleId: null, session: null, raf: 0,
    source: { width: 1920, height: 1080, duration_s: 0 }, facecam: null,
    gamingCrop: { mode: 'auto', facecam: null, gameplay: null },
    start_s: 0, end_s: 30, segments: [], curSeg: 0, timeline: [], peak: null, wordsVersion: 0, wordsTimer: null,
  },
};

// Registry callback untuk mencegah circular import antar view
export const hooks = {};

export async function api(path, { method = 'GET', body } = {}) {
  const res = await fetch(S.B.url + path, {
    method,
    headers: { 'X-AryoClip-Token': S.B.token, 'X-Klipku-Token': S.B.token, ...(body ? { 'Content-Type': 'application/json' } : {}) },
    body: typeof body === 'string' ? body : (body ? JSON.stringify(body) : undefined),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(typeof data.detail === 'string' ? data.detail : `HTTP ${res.status}`);
  return data;
}

export const media = (path) => `${S.B.url}${path}${path.includes('?') ? '&' : '?'}t=${S.B.token}`;

export async function uploadFile(kind, file, options) {
  const headers = { 'X-AryoClip-Token': S.B.token, 'X-Klipku-Token': S.B.token };
  if (options) {
    const encoded = encodeURIComponent(JSON.stringify(options));
    headers['X-AryoClip-Session'] = encoded;
    headers['X-Klipku-Session'] = encoded;
  }
  const res = await fetch(`${S.B.url}/web-upload/${kind}?filename=${encodeURIComponent(file.name)}`, {
    method: 'POST', headers, body: file,
  });
  const result = await res.json();
  if (!res.ok) throw new Error(result.detail || `HTTP ${res.status}`);
  return result;
}

let toastTimer;
export function toast(msg, bad = false) {
  const t = $('toast');
  t.textContent = msg;
  t.className = 'toast' + (bad ? ' bad' : '');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.add('hidden'), bad ? 7000 : 3500);
}

export function el(tag, attrs = {}, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'class') e.className = v;
    else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (v !== null && v !== undefined && v !== false) e.setAttribute(k, v === true ? '' : v);
  }
  for (const k of kids.flat()) if (k !== null && k !== undefined && k !== false) e.append(k);
  return e;
}

export function choice(id, onChange) {
  const box = $(id);
  const set = (v) => box.querySelectorAll('button').forEach((x) => {
    const on = x.dataset.v === v;
    x.classList.toggle('on', on);
    if (x.getAttribute('role') === 'radio' || box.getAttribute('role') === 'radiogroup') x.setAttribute('aria-checked', String(on));
  });
  box.addEventListener('click', (ev) => {
    const b = ev.target.closest('button');
    if (!b || !box.contains(b)) return;
    set(b.dataset.v);
    onChange && onChange(b.dataset.v);
  });
  return { get: () => (box.querySelector('button.on') || {}).dataset?.v, set };
}

export function fmtDur(s) {
  if (!s && s !== 0) return '';
  s = Math.round(s);
  return s >= 3600
    ? `${Math.floor(s / 3600)}:${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`
    : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

export function fmtDurDec(s) {
  if (!Number.isFinite(s)) return '0:00.0';
  s = Math.max(0, s);
  const whole = Math.floor(s);
  const tenths = Math.floor((s - whole) * 10 + 1e-6);
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const sec = String(whole % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${sec}.${tenths}` : `${m}:${sec}.${tenths}`;
}

export function fmtElapsed(sec) {
  sec = Math.max(0, Math.round(sec));
  const m = Math.floor(sec / 60);
  return m ? `${m} mnt ${sec % 60} dtk` : `${sec} dtk`;
}

export function overallPct(stage, pct) {
  if (stage === 'done') return 100;
  const i = STAGES.indexOf(stage);
  if (i < 0) return 0;
  const before = STAGES.slice(0, i).reduce((a, s) => a + WEIGHT[s], 0);
  return Math.min(100, (before + WEIGHT[stage] * (pct || 0) / 100) * 100);
}

export function clipSegs(c) {
  try {
    const arr = Array.isArray(c.segments) ? c.segments : JSON.parse(c.segments || '[]');
    return Array.isArray(arr) ? arr.filter((x) => x && Number(x.e) > Number(x.s)) : [];
  } catch { return []; }
}
