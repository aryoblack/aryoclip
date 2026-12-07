import { $, K, S, api, el, hooks, isWeb, media, toast, uploadFile } from './core.js';

const DYNAMIC_MODELS = {};

function syncModelChips() {
  const cur = $('model').value.trim();
  document.querySelectorAll('#model-chips button').forEach((b) => b.classList.toggle('on', b.dataset.m === cur));
}

function fillModels(provider) {
  const dl = $('models');
  const chips = $('model-chips');
  const stEl = $('model-status');
  dl.innerHTML = '';
  if (chips) chips.innerHTML = '';
  const dyn = DYNAMIC_MODELS[provider];
  const list = (dyn && dyn.models) || (S.settingsCache && S.settingsCache.providers[provider] && S.settingsCache.providers[provider].models) || [];
  if (stEl) stEl.textContent = dyn && dyn.fromApi ? `(${list.length} model dari API key)` : '';
  list.forEach((m, idx) => {
    dl.append(el('option', { value: m }));
    if (chips && idx < 18) {
      chips.append(el('button', {
        type: 'button', 'data-m': m, class: $('model').value.trim() === m ? 'on' : '',
        onclick: async () => {
          $('model').value = m;
          syncModelChips();
          await api('/settings', { method: 'PUT', body: { model: m } });
          toast(`Model ${m} dipilih.`);
          hooks.refreshRunNote();
        },
      }, m));
    }
  });
  if (chips && list.length > 18) {
    chips.append(el('span', { class: 'hint', style: 'align-self:center;font-size:11.5px' }, `+${list.length - 18} lainnya (ketik di kotak)`));
  }
  syncModelChips();
}

async function fetchProviderModels(provider, silent = false) {
  const btn = $('refresh-models');
  const stEl = $('model-status');
  if (btn) btn.disabled = true;
  if (stEl) stEl.textContent = 'memuat…';
  try {
    const r = await api(`/settings/models/${provider}`);
    if (r.ok && Array.isArray(r.models) && r.models.length) {
      DYNAMIC_MODELS[provider] = { models: r.models, fromApi: true };
      if ($('provider').value === provider) fillModels(provider);
      if (!silent) toast(`${r.models.length} model dimuat dari ${S.settingsCache.providers[provider].label}.`);
    } else {
      if (stEl) stEl.textContent = '';
      if (!silent) toast(r.message || 'Gagal memuat daftar model.', true);
    }
  } catch (e) {
    if (stEl) stEl.textContent = '';
    if (!silent) toast(e.message, true);
  }
  if (btn) btn.disabled = false;
}

// ---------- Transkrip offline ----------
let modelTimer = null;
function renderModels(ws) {
  const box = $('tr-models');
  box.innerHTML = '';
  let busy = false;
  for (const [k, m] of Object.entries(ws)) {
    let right;
    if (m.installed) {
      right = el('span', { class: 'row' }, el('span', { class: 'ok' }, 'terpasang'),
        el('button', {
          class: 'ghost sm',
          onclick: async () => {
            if (!confirm(`Hapus model ${m.label}?`)) return;
            renderModels(await api(`/models/whisper/${k}`, { method: 'DELETE' }));
          },
        }, 'Hapus'));
    } else if (m.downloading) {
      busy = true;
      const bar = el('span', { class: 'meter' }, el('span', { style: `width:${m.pct}%` }));
      right = el('span', { class: 'row' }, bar, el('span', { class: 'hint' }, `${m.pct}%`));
    } else {
      right = el('span', { class: 'row' }, m.error ? el('span', { class: 'bad hint' }, m.error) : null,
        el('button', {
          class: 'ghost sm',
          onclick: async () => {
            renderModels(await api(`/models/whisper/${k}/download`, { method: 'POST' }));
          },
        }, 'Unduh'));
    }
    box.append(el('div', { class: 'mrow' }, el('span', {}, m.label), right));
  }
  clearTimeout(modelTimer);
  if (busy) modelTimer = setTimeout(async () => renderModels(await api('/models/whisper')), 500);
}

function fillTranscribe(st) {
  $('tr-mode').value = st.transcribe_mode || 'online';
  $('tr-device').value = st.whisper_device || 'auto';
  const sel = $('tr-model');
  sel.innerHTML = '';
  Object.entries(st.whisper).forEach(([k, m]) => sel.append(el('option', { value: k, selected: k === st.whisper_model }, m.label)));
  renderModels(st.whisper);
}

// ---------- Watermark ----------
function wmUi() {
  const mode = $('wm-mode').value;
  document.querySelectorAll('.wm-text').forEach((e) => e.classList.toggle('hidden', mode !== 'text'));
  document.querySelectorAll('.wm-img').forEach((e) => e.classList.toggle('hidden', mode !== 'image'));
  $('wm-op-val').textContent = `${$('wm-op').value}%`;
  $('wm-size-val').textContent = `${$('wm-size').value}% lebar video`;
}
function fillWatermark(st) {
  const w = st.watermark || {};
  $('wm-mode').value = w.mode || 'off';
  $('wm-pos').value = w.position || 'tr';
  $('wm-text').value = w.text || '';
  $('wm-op').value = Math.round((w.opacity ?? 0.85) * 100);
  $('wm-size').value = Math.round((w.size ?? 0.18) * 100);
  const img = $('wm-preview');
  img.classList.toggle('hidden', !st.watermark_image);
  if (st.watermark_image) img.src = media('/settings/watermark-image') + `&v=${Date.now()}`;
  wmUi();
}

// ---------- BGM ----------
function fillBgm(st) {
  const b = st.bgm || {};
  $('bgm-enabled').checked = !!b.enabled;
  $('bgm-duck').checked = b.ducking !== false;
  const vol = Math.round((b.volume ?? 0.18) * 100);
  $('bgm-vol').value = vol;
  $('bgm-vol-val').textContent = `${vol}%`;
  const has = !!st.bgm_audio;
  $('bgm-status').textContent = has ? 'Audio BGM tersimpan' : 'Belum ada audio';
  $('bgm-del').classList.toggle('hidden', !has);
}

// ---------- Cookies ----------
function renderCookiesFileStatus(cf) {
  const info = cf || { exists: false, entries: 0, yt_entries: 0 };
  const st = $('ck-file-st');
  const del = $('ck-del');
  if (info.exists) {
    st.textContent = info.yt_entries
      ? `Tersimpan (${info.yt_entries} cookies YouTube/Google)`
      : `Tersimpan (${info.entries} baris · belum ada youtube.com)`;
    st.className = info.yt_entries ? 'ok' : 'warn';
    del.classList.remove('hidden');
  } else {
    st.textContent = 'Belum ada file';
    st.className = 'hint';
    del.classList.add('hidden');
  }
}
function ckUi() {
  const mode = $('ck-mode').value;
  document.querySelectorAll('.ck-file').forEach((e) => e.classList.toggle('hidden', mode !== 'file'));
  document.querySelectorAll('.ck-browser').forEach((e) => e.classList.toggle('hidden', mode !== 'browser'));
}
function fillCookies(st) {
  $('ck-mode').value = st.cookies_mode || 'off';
  $('ck-browser').value = st.cookies_browser || 'firefox';
  renderCookiesFileStatus(st.cookies_file);
  $('ck-test-st').textContent = '';
  $('ck-test-st').className = 'hint';
  ckUi();
}

// ---------- yt-dlp & App Update ----------
async function loadYtdlp() {
  $('yt-ver').textContent = 'Mengecek versi…';
  try {
    const r = await api('/engine/ytdlp');
    $('yt-ver').textContent = r.latest
      ? (r.active === r.latest ? `Versi ${r.active} (terbaru)` : `Versi ${r.active}, terbaru ${r.latest}`)
      : `Versi ${r.active} (tidak bisa cek versi terbaru)`;
  } catch { $('yt-ver').textContent = 'Versi tidak diketahui'; }
}

const APP_UP = { info: null, dl: null, timer: null };
function fmtSize(bytes) {
  if (!bytes) return '0 KB';
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function renderAppUpdate() {
  const info = APP_UP.info;
  const dl = APP_UP.dl || { state: 'idle' };
  const st = $('app-ver-status');
  const dlBtn = $('app-download-update');
  const instBtn = $('app-install-update');
  const box = $('app-up-box');
  const txt = $('app-up-text');
  const pct = $('app-up-pct');
  const bar = $('app-up-bar');
  const cancelBtn = $('app-up-cancel');
  const sideBtn = $('side-update');
  const sideLbl = $('side-update-lbl');

  const hasUp = Boolean(info && info.has_update && info.latest);
  const busy = dl.state === 'downloading' || dl.state === 'verifying';
  const isPatch = (dl.mode || (info && info.update_mode)) === 'patch';
  const ready = dl.state === 'ready' && (dl.mode === 'patch' || Boolean(dl.installer_path));

  if (hasUp || busy || ready) {
    sideBtn.classList.remove('hidden');
    if (dl.state === 'downloading') sideLbl.textContent = `Mengunduh ${Math.floor(dl.pct || 0)}%`;
    else if (dl.state === 'verifying') sideLbl.textContent = 'Memverifikasi…';
    else if (ready) sideLbl.textContent = dl.mode === 'patch' ? `Restart v${dl.version || info.latest}` : `Pasang v${dl.version || info.latest}`;
    else sideLbl.textContent = `Update v${info.latest}`;
  } else {
    sideBtn.classList.add('hidden');
  }

  if (info) {
    st.dataset.checked = '1';
    if (hasUp) {
      const sz = info.asset_size ? ` · ${fmtSize(info.asset_size)}` : '';
      const modeTag = info.update_mode === 'patch' ? ' · update cepat tanpa installer' : '';
      st.textContent = `Tersedia v${info.latest} (terpasang v${info.current}${sz}${modeTag})`;
      st.className = 'ok';
    } else if (!info.latest) {
      st.textContent = `Versi ${info.current} · ${info.message || 'Belum ada rilis di GitHub'}`;
      st.className = 'hint';
    } else {
      st.textContent = `Versi ${info.current} (sudah terbaru)`;
      st.className = 'ok';
    }
  }

  dlBtn.classList.toggle('hidden', !hasUp || busy || ready);
  if (hasUp) {
    dlBtn.textContent = info.can_download
      ? (info.update_mode === 'patch' ? 'Update cepat' : 'Update sekarang')
      : 'Buka rilis ↗';
  }
  instBtn.classList.toggle('hidden', !ready);
  if (ready) instBtn.textContent = dl.mode === 'patch' ? 'Restart sekarang' : 'Pasang & restart';
  $('app-check-update').disabled = busy;

  const showBox = busy || ready || dl.state === 'error';
  box.classList.toggle('hidden', !showBox);
  cancelBtn.classList.toggle('hidden', dl.state !== 'downloading');
  if (dl.state === 'downloading') {
    const prog = dl.total ? `${fmtSize(dl.bytes || 0)} / ${fmtSize(dl.total)}` : fmtSize(dl.bytes || 0);
    txt.textContent = `${isPatch ? 'Mengunduh update cepat' : 'Mengunduh AryoClip'} v${dl.version} · ${prog}`;
    txt.className = 'hint';
    pct.textContent = `${Math.floor(dl.pct || 0)}%`;
    bar.style.width = `${dl.pct || 0}%`;
  } else if (dl.state === 'verifying') {
    txt.textContent = `Memverifikasi checksum SHA256 v${dl.version}…`;
    txt.className = 'hint';
    pct.textContent = '99%';
    bar.style.width = '99%';
  } else if (ready) {
    txt.textContent = dl.mode === 'patch'
      ? `Update cepat v${dl.version} terpasang (terverifikasi SHA256). Klik Restart sekarang untuk memakai versi baru.`
      : `AryoClip v${dl.version} siap dipasang (terverifikasi SHA256).`;
    txt.className = 'ok hint';
    pct.textContent = '100%';
    bar.style.width = '100%';
  } else if (dl.state === 'error') {
    txt.textContent = dl.error || 'Unduhan pembaruan gagal.';
    txt.className = 'bad hint';
    pct.textContent = '';
    bar.style.width = '0%';
  }
}

async function pollAppUpdate() {
  clearTimeout(APP_UP.timer);
  try {
    APP_UP.dl = await api('/engine/app-update/status');
    renderAppUpdate();
    if (APP_UP.dl.state === 'downloading' || APP_UP.dl.state === 'verifying') {
      APP_UP.timer = setTimeout(pollAppUpdate, 400);
    } else if (APP_UP.dl.state === 'ready') {
      toast(APP_UP.dl.mode === 'patch'
        ? `Update cepat v${APP_UP.dl.version} siap! Klik "Restart sekarang" (tanpa installer).`
        : `AryoClip v${APP_UP.dl.version} selesai diunduh! Klik "Pasang & restart" untuk memperbarui.`);
    } else if (APP_UP.dl.state === 'error') {
      toast(APP_UP.dl.error || 'Unduh update gagal.', true);
    }
  } catch { /* abaikan */ }
}

export async function checkAppUpdate(silent = false) {
  const b = $('app-check-update');
  const st = $('app-ver-status');
  if (!silent) {
    b.disabled = true; b.textContent = 'Mengecek…';
    st.textContent = 'Menghubungi GitHub…'; st.className = 'hint';
  }
  try {
    const r = await api('/engine/app-update');
    APP_UP.info = r;
    if (r.download) APP_UP.dl = r.download;
    renderAppUpdate();
    if (APP_UP.dl && (APP_UP.dl.state === 'downloading' || APP_UP.dl.state === 'verifying')) pollAppUpdate();
    if (!silent) {
      if (r.has_update && r.latest) toast(`Versi baru AryoClip v${r.latest} tersedia!`);
      else if (!r.latest) toast(`AryoClip v${r.current}. ${r.message || ''}`);
      else toast(`AryoClip sudah versi terbaru (v${r.current}).`);
    }
  } catch (e) {
    if (!silent) {
      st.textContent = `Versi ${S.APP_VERSION || '?'} · gagal cek update`;
      st.className = 'bad hint';
      toast(e.message, true);
    }
  }
  if (!silent) { b.disabled = false; b.textContent = 'Cek versi terbaru'; }
}

export async function loadSettings() {
  let st;
  try { st = await api('/settings'); } catch (e) { return toast(e.message, true); }
  S.settingsCache = st;
  fillTranscribe(st.settings);
  fillWatermark(st.settings);
  fillBgm(st.settings);
  fillCookies(st.settings);
  if (S.APP_VERSION && !$('app-ver-status').dataset.checked) {
    $('app-ver-status').textContent = `Versi ${S.APP_VERSION}`;
  }
  if (!isWeb) loadYtdlp();
  const prov = $('provider');
  prov.innerHTML = '';
  for (const [k, p] of Object.entries(st.providers)) prov.append(el('option', { value: k, selected: k === st.settings.provider }, p.label));
  $('custom-base-url').value = st.settings.custom_base_url || 'http://127.0.0.1:11434/v1';
  $('custom-llm-box').classList.toggle('hidden', st.settings.provider !== 'custom');
  $('video-encoder').value = st.settings.video_encoder || 'auto';
  $('audio-norm').checked = st.settings.audio_normalize !== false;
  if ($('audio-denoise')) $('audio-denoise').checked = Boolean(st.settings.audio_denoise);
  if (st.settings.hwaccel) {
    $('hw-status').textContent = `· Terdeteksi: ${st.settings.hwaccel.preferred_label}`;
  }
  $('model').value = st.settings.model;
  fillModels(st.settings.provider);
  if ((st.keys[st.settings.provider] || st.providers[st.settings.provider].key_optional) && !DYNAMIC_MODELS[st.settings.provider]) {
    fetchProviderModels(st.settings.provider, true);
  }
  $('outdir').textContent = st.settings.output_dir_effective;

  const keys = $('keys');
  keys.innerHTML = '';
  for (const [k, p] of Object.entries(st.providers)) {
    const inp = el('input', { type: 'password', placeholder: st.keys[k] ? 'tersimpan (isi untuk mengganti)' : 'tempel API key', autocomplete: 'off' });
    const stat = el('span', { class: `st ${st.keys[k] ? 'ok' : 'hint'}` }, st.keys[k] ? 'tersimpan' : 'kosong');
    keys.append(el('div', { class: 'keyrow' },
      el('span', {}, p.label, ' ', el('a', { href: '#', class: 'hint', onclick: (ev) => { ev.preventDefault(); K.openExternal(p.key_url); } }, 'ambil key')),
      inp,
      el('button', {
        class: 'ghost sm',
        onclick: async () => {
          try {
            const val = inp.value.trim();
            await api(`/settings/keys/${k}`, { method: 'PUT', body: { key: val } });
            delete DYNAMIC_MODELS[k];
            let autoSwitched = false;
            if (val && st.settings.provider !== k && !st.keys[st.settings.provider]) {
              const defModel = (st.providers[k] && st.providers[k].models[0]) || '';
              await api('/settings', { method: 'PUT', body: { provider: k, model: defModel } });
              autoSwitched = true;
            }
            if (!val) toast(`Key ${p.label} dihapus.`);
            else if (autoSwitched) toast(`Key ${p.label} disimpan & dipilih sebagai AI aktif.`);
            else toast(`Key ${p.label} disimpan.`);
            await loadSettings();
            hooks.refreshRunNote();
          } catch (e) { toast(e.message, true); }
        },
      }, 'Simpan'),
      el('button', {
        class: 'ghost sm',
        onclick: async () => {
          stat.textContent = 'mengecek…';
          const r = await api(`/settings/test-key/${k}`, { method: 'POST' });
          stat.textContent = r.message; stat.className = `st ${r.ok ? 'ok' : 'bad'}`;
          if (r.ok && $('provider').value === k) fetchProviderModels(k, true);
        },
      }, 'Tes'),
      stat));
  }
}

// Event bindings
$('refresh-models').onclick = () => fetchProviderModels($('provider').value, false);
$('provider').addEventListener('change', async () => {
  const p = $('provider').value;
  $('custom-llm-box').classList.toggle('hidden', p !== 'custom');
  const cached = DYNAMIC_MODELS[p] && DYNAMIC_MODELS[p].models;
  const model = (cached && cached[0]) || S.settingsCache.providers[p].models[0];
  $('model').value = model;
  fillModels(p);
  await api('/settings', { method: 'PUT', body: { provider: p, model } });
  toast('Provider diganti.');
  hooks.refreshRunNote();
  if (S.settingsCache && (S.settingsCache.keys[p] || S.settingsCache.providers[p].key_optional) && !DYNAMIC_MODELS[p]) {
    fetchProviderModels(p, true);
  }
});
$('custom-base-save').onclick = async () => {
  const url = $('custom-base-url').value.trim();
  if (!url) return toast('Isi Base URL dulu.', true);
  try {
    await api('/settings', { method: 'PUT', body: { custom_base_url: url } });
    delete DYNAMIC_MODELS.custom;
    await fetchProviderModels('custom', false);
    hooks.refreshRunNote();
  } catch (e) { toast(e.message, true); }
};
$('video-encoder').onchange = async () => {
  try { await api('/settings', { method: 'PUT', body: { video_encoder: $('video-encoder').value } }); toast('Encoder video disimpan.'); }
  catch (e) { toast(e.message, true); }
};
$('audio-norm').onchange = async () => {
  try { await api('/settings', { method: 'PUT', body: { audio_normalize: $('audio-norm').checked, audio_denoise: Boolean($('audio-denoise')?.checked) } }); toast('Pengaturan audio disimpan.'); }
  catch (e) { toast(e.message, true); }
};
$('model').addEventListener('change', async () => {
  const m = $('model').value.trim();
  if (!m) return;
  syncModelChips();
  await api('/settings', { method: 'PUT', body: { model: m } });
  toast('Model disimpan.');
  hooks.refreshRunNote();
});
$('pick-out').onclick = async () => {
  const p = await K.pickFolder();
  if (!p) return;
  try { await api('/settings', { method: 'PUT', body: { output_dir: p } }); loadSettings(); toast('Folder hasil diganti.'); }
  catch (e) { toast(e.message, true); }
};
$('selftest').onclick = async () => {
  const b = $('selftest');
  b.disabled = true; b.textContent = 'Menguji…';
  const t = $('selftest-out');
  t.innerHTML = '';
  try {
    const r = await api('/selftest', { method: 'POST' });
    for (const x of r.results) t.append(el('tr', {}, el('td', { class: x.ok ? 'ok' : 'bad' }, x.ok ? '✓' : '✗'), el('td', {}, x.test, el('div', { class: 'hint' }, x.detail))));
    t.append(el('tr', {}, el('td', { class: r.ok ? 'ok' : 'bad' }, r.ok ? '✓' : '✗'), el('td', {}, r.ok ? 'Semua lulus' : 'Ada yang gagal')));
  } catch (e) { toast(e.message, true); }
  b.disabled = false; b.textContent = 'Jalankan tes';
};

$('tr-mode').addEventListener('change', async () => {
  const mode = $('tr-mode').value;
  await api('/settings', { method: 'PUT', body: { transcribe_mode: mode } });
  const m = S.settingsCache.settings.whisper[$('tr-model').value];
  toast(mode === 'offline' && !m.installed ? 'Mode offline aktif. Unduh modelnya dulu sebelum Run pipeline.' : 'Mode transkrip disimpan.');
  hooks.refreshRunNote();
});
$('tr-model').addEventListener('change', async () => {
  await api('/settings', { method: 'PUT', body: { whisper_model: $('tr-model').value } });
  toast('Model offline dipilih.');
  hooks.refreshRunNote();
});
$('tr-device').addEventListener('change', async () => {
  await api('/settings', { method: 'PUT', body: { whisper_device: $('tr-device').value } });
  toast('Perangkat offline disimpan.');
});

['wm-mode', 'wm-op', 'wm-size'].forEach((id) => $(id).addEventListener('input', wmUi));
$('wm-pick').onclick = async () => {
  const p = await K.pickImage();
  if (!p) return;
  try {
    if (isWeb) await uploadFile('logo', p);
    else await api('/settings/watermark-image', { method: 'PUT', body: { path: p } });
    const img = $('wm-preview');
    img.src = media('/settings/watermark-image') + `&v=${Date.now()}`;
    img.classList.remove('hidden');
    toast('Logo disimpan.');
  } catch (e) { toast(e.message, true); }
};
$('wm-save').onclick = async () => {
  const mode = $('wm-mode').value;
  if (mode === 'text' && !$('wm-text').value.trim()) return toast('Isi teks watermark dulu.', true);
  if (mode === 'image' && $('wm-preview').classList.contains('hidden')) return toast('Pilih gambar logo dulu.', true);
  try {
    await api('/settings', {
      method: 'PUT',
      body: {
        watermark: {
          mode, text: $('wm-text').value.trim(), position: $('wm-pos').value,
          opacity: Number($('wm-op').value) / 100, size: Number($('wm-size').value) / 100,
        },
      },
    });
    toast(mode === 'off' ? 'Watermark dimatikan.' : 'Watermark disimpan.');
  } catch (e) { toast(e.message, true); }
};

async function saveBgm() {
  try {
    await api('/settings', {
      method: 'PUT',
      body: {
        bgm: {
          enabled: $('bgm-enabled').checked,
          volume: Number($('bgm-vol').value) / 100,
          ducking: $('bgm-duck').checked,
        },
      },
    });
    toast('Pengaturan BGM disimpan.');
  } catch (e) { toast(e.message, true); }
}
$('bgm-vol').addEventListener('input', () => { $('bgm-vol-val').textContent = `${$('bgm-vol').value}%`; });
['bgm-enabled', 'bgm-duck', 'bgm-vol'].forEach((id) => $(id).addEventListener('change', saveBgm));
$('bgm-pick').onclick = async () => {
  const p = await K.pickAudio();
  if (!p) return;
  try {
    if (isWeb) await uploadFile('bgm', p);
    else await api('/settings/bgm-audio', { method: 'PUT', body: { path: p } });
    $('bgm-status').textContent = 'Audio BGM tersimpan';
    $('bgm-del').classList.remove('hidden');
    toast('Audio BGM disimpan.');
  } catch (e) { toast(e.message, true); }
};
$('bgm-del').onclick = async () => {
  try {
    await api('/settings/bgm-audio', { method: 'DELETE' });
    $('bgm-enabled').checked = false;
    $('bgm-status').textContent = 'Belum ada audio';
    $('bgm-del').classList.add('hidden');
    toast('Audio BGM dihapus.');
  } catch (e) { toast(e.message, true); }
};

$('ck-mode').addEventListener('change', async () => {
  ckUi();
  const mode = $('ck-mode').value;
  try {
    await api('/settings', { method: 'PUT', body: { cookies_mode: mode } });
    $('ck-test-st').textContent = '';
    toast(mode === 'off' ? 'Cookies YouTube dimatikan.' : 'Mode Cookies YouTube disimpan.');
  } catch (e) { toast(e.message, true); }
});
$('ck-browser').addEventListener('change', async () => {
  try {
    await api('/settings', { method: 'PUT', body: { cookies_browser: $('ck-browser').value } });
    $('ck-test-st').textContent = '';
    toast(`Browser cookies diatur ke ${$('ck-browser').selectedOptions[0].textContent}.`);
  } catch (e) { toast(e.message, true); }
});
$('ck-pick').onclick = () => { $('ck-file-inp').value = ''; $('ck-file-inp').click(); };
$('ck-file-inp').addEventListener('change', async (ev) => {
  const f = ev.target.files && ev.target.files[0];
  if (!f) return;
  try {
    const content = await f.text();
    const r = await api('/settings/cookies', { method: 'PUT', body: { content } });
    $('ck-mode').value = 'file';
    ckUi();
    renderCookiesFileStatus(r.cookies_file);
    $('ck-test-st').textContent = r.message || 'Tersimpan.';
    $('ck-test-st').className = r.yt_entries > 0 ? 'ok' : 'warn';
    toast(r.yt_entries > 0 ? 'cookies.txt berhasil disimpan.' : (r.message || 'cookies.txt disimpan.'), r.yt_entries === 0);
  } catch (e) { toast(e.message, true); }
});
$('ck-del').onclick = async () => {
  if (!confirm('Hapus file cookies.txt yang tersimpan?')) return;
  try {
    const r = await api('/settings/cookies', { method: 'DELETE' });
    $('ck-mode').value = 'off';
    ckUi();
    renderCookiesFileStatus(r.cookies_file);
    $('ck-test-st').textContent = '';
    toast('File cookies.txt dihapus.');
  } catch (e) { toast(e.message, true); }
};
$('ck-test').onclick = async () => {
  const b = $('ck-test'), st = $('ck-test-st');
  b.disabled = true; st.textContent = 'Mengecek…'; st.className = 'hint';
  try {
    const r = await api('/settings/test-cookies', { method: 'POST' });
    st.textContent = r.message || (r.ok ? 'OK' : 'Gagal');
    st.className = r.ok ? 'ok' : 'bad';
  } catch (e) { st.textContent = e.message; st.className = 'bad'; }
  b.disabled = false;
};

$('yt-update').onclick = async () => {
  const b = $('yt-update');
  b.disabled = true; b.textContent = 'Mengupdate…';
  try {
    const r = await api('/engine/update-ytdlp', { method: 'POST' });
    if (!r.updated) toast(`yt-dlp sudah versi terbaru (${r.latest}).`);
    else if (confirm(`yt-dlp ${r.latest} terpasang. Buka ulang AryoClip sekarang supaya dipakai?`)) K.relaunch();
    else toast('Update berlaku setelah AryoClip dibuka ulang.');
  } catch (e) { toast(e.message, true); }
  b.disabled = false; b.textContent = 'Update yt-dlp';
  loadYtdlp();
};

$('app-check-update').onclick = () => checkAppUpdate(false);
$('app-download-update').onclick = async () => {
  if (!APP_UP.info) return;
  if (!APP_UP.info.can_download) {
    if (APP_UP.info.url && K) K.openExternal(APP_UP.info.url);
    return;
  }
  try { APP_UP.dl = await api('/engine/app-update/download', { method: 'POST' }); renderAppUpdate(); pollAppUpdate(); }
  catch (e) { toast(e.message, true); }
};
$('app-up-cancel').onclick = async () => {
  try {
    APP_UP.dl = await api('/engine/app-update/cancel', { method: 'POST' });
    clearTimeout(APP_UP.timer);
    renderAppUpdate();
    toast('Unduhan update dibatalkan.');
  } catch (e) { toast(e.message, true); }
};
$('app-install-update').onclick = async () => {
  const dl = APP_UP.dl;
  if (!dl || !K) return;
  if (S.ACTIVE_ID && !confirm('Sedang ada proses video berjalan. Tutup AryoClip dan pasang update sekarang?')) return;
  try {
    if (dl.mode === 'patch') {
      toast(`Membuka ulang AryoClip dengan v${dl.version}…`);
      await K.relaunch();
      return;
    }
    if (!dl.installer_path || !K.installUpdate) return;
    toast('Menutup AryoClip dan menjalankan installer pembaruan…');
    await K.installUpdate(dl.installer_path);
  } catch (e) { toast(e.message, true); }
};
$('side-update').onclick = () => {
  hooks.show('settings');
  setTimeout(() => {
    const p = $('panel-engine');
    if (p) p.scrollIntoView({ behavior: 'smooth', block: 'start' });
    const dl = APP_UP.dl || { state: 'idle' };
    const ready = dl.state === 'ready' && (dl.mode === 'patch' || Boolean(dl.installer_path));
    const busy = dl.state === 'downloading' || dl.state === 'verifying';
    if (ready) {
      $('app-install-update')?.click();
    } else if (!busy && APP_UP.info?.has_update) {
      $('app-download-update')?.click();
    }
  }, 120);
};
if ($('about-repo')) $('about-repo').onclick = () => K.openExternal('https://github.com/aryoblack/aryoclip');

async function loadMediaKeysStatus() {
  if (!window.aryoclip?.mediaKeyStatus) return;
  try {
    const st = await window.aryoclip.mediaKeyStatus();
    const elStat = $('set-el-stat');
    const pxStat = $('set-px-stat');
    const elInp = $('set-el-key');
    const pxInp = $('set-px-key');
    if (elStat) {
      elStat.textContent = st.elevenlabs ? 'tersimpan' : 'kosong';
      elStat.className = `st ${st.elevenlabs ? 'ok' : 'hint'}`;
    }
    if (pxStat) {
      pxStat.textContent = st.pexels ? 'tersimpan' : 'kosong';
      pxStat.className = `st ${st.pexels ? 'ok' : 'hint'}`;
    }
    if (elInp) elInp.placeholder = st.elevenlabs ? 'tersimpan (isi untuk mengganti)' : 'tempel ElevenLabs API key';
    if (pxInp) pxInp.placeholder = st.pexels ? 'tersimpan (isi untuk mengganti)' : 'tempel Pexels API key';
  } catch { /* ignore */ }
}

$('el-key-link')?.addEventListener('click', (ev) => {
  ev.preventDefault();
  K.openExternal('https://elevenlabs.io/app/settings/api-keys');
});
$('px-key-link')?.addEventListener('click', (ev) => {
  ev.preventDefault();
  K.openExternal('https://www.pexels.com/api/');
});

$('set-el-save')?.addEventListener('click', async () => {
  try {
    const val = ($('set-el-key')?.value || '').trim();
    await window.aryoclip?.saveMediaKey?.('elevenlabs', val);
    if ($('set-el-key')) $('set-el-key').value = '';
    toast(val ? 'API Key ElevenLabs disimpan di Credential Manager.' : 'API Key ElevenLabs dihapus.');
    loadMediaKeysStatus();
  } catch (e) {
    toast(`Gagal simpan ElevenLabs key: ${e}`, true);
  }
});

$('set-px-save')?.addEventListener('click', async () => {
  try {
    const val = ($('set-px-key')?.value || '').trim();
    await window.aryoclip?.saveMediaKey?.('pexels', val);
    if ($('set-px-key')) $('set-px-key').value = '';
    toast(val ? 'API Key Pexels disimpan di Credential Manager.' : 'API Key Pexels dihapus.');
    loadMediaKeysStatus();
  } catch (e) {
    toast(`Gagal simpan Pexels key: ${e}`, true);
  }
});

hooks.loadSettings = async () => {
  await loadSettings();
  await loadMediaKeysStatus();
};
