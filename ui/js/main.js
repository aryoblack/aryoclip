import { $, CREATOR, K, S, api, hooks, isWeb, toast } from './core.js';
import { pollActive } from './nav.js';
import { initUiShell, refreshAiStatus } from './ui-shell.js';
import './dashboard.js';
import './discovery.js';
import './narrate.js';
import './voice_studio.js';
import './quote_video.js';
import './background_generator.js';
import './autoclipper.js';
import './social_publisher.js';
import './thumbnail_studio.js';
import './audio.js';
import './queue.js';
import './youtube.js';
import { refreshRunNote, updateMoreSummary } from './create.js';
import './session.js';
import './exports.js';
import { loadStyles } from './editor.js';
import { checkAppUpdate } from './settings.js';

const WL = { gate: false, unlocked: false, timer: null };

function openSupportModal(gateMode = false) {
  WL.gate = gateMode;
  WL.unlocked = !gateMode;
  clearInterval(WL.timer);
  $('wl-yt-handle').textContent = CREATOR.youtubeHandle;
  $('wl-title').textContent = gateMode ? 'Selamat datang di AryoClip' : 'Dukung Aryo Coding';
  $('wl-desc').innerHTML = gateMode
    ? '<b>AI-Powered Video Clipping Studio</b> oleh <b>Aryo Coding</b> — 100% gratis &amp; open-source. Sebelum mulai bikin klip, yuk dukung lewat subscribe YouTube atau gift Saweria.'
    : 'Terima kasih sudah memakai <b>AryoClip</b>! Dukunganmu lewat subscribe YouTube atau gift Saweria bikin studio open-source ini terus berkembang.';

  const enter = $('wl-enter');
  const skip = $('wl-skip');
  if (gateMode) {
    enter.disabled = true;
    enter.textContent = 'Klik YouTube atau Saweria dulu';
    skip.classList.remove('hidden');
    skip.disabled = true;
    let sec = 5;
    skip.textContent = `Sudah subscribe? Lanjut dalam ${sec}d…`;
    WL.timer = setInterval(() => {
      sec -= 1;
      if (sec <= 0) {
        clearInterval(WL.timer);
        skip.disabled = false;
        skip.textContent = 'Saya sudah subscribe, lanjut ke aplikasi';
      } else {
        skip.textContent = `Sudah subscribe? Lanjut dalam ${sec}d…`;
      }
    }, 1000);
  } else {
    enter.disabled = false;
    enter.textContent = 'Tutup';
    skip.classList.add('hidden');
  }
  $('welcome-modal').classList.remove('hidden');
}

function markSupported(cardId, pillId) {
  $(cardId).classList.add('done');
  $(pillId).textContent = '✓ Terima kasih!';
  if (WL.gate && !WL.unlocked) {
    WL.unlocked = true;
    clearInterval(WL.timer);
    const enter = $('wl-enter');
    enter.disabled = false;
    enter.textContent = 'Terima kasih! Mulai Pakai AryoClip →';
    $('wl-skip').classList.add('hidden');
  }
}

async function finishWelcome() {
  clearInterval(WL.timer);
  $('welcome-modal').classList.add('hidden');
  if (WL.gate) {
    try { localStorage.setItem('aryoclip_welcome_seen', '1'); } catch { /* abaikan */ }
    try { await api('/settings', { method: 'PUT', body: { welcome_seen: true } }); } catch { /* abaikan */ }
  }
}

$('wl-yt').onclick = () => {
  if (K) K.openExternal(CREATOR.youtubeUrl);
  markSupported('wl-yt', 'wl-yt-pill');
};
$('wl-saweria').onclick = () => {
  if (K) K.openExternal(CREATOR.saweriaUrl);
  markSupported('wl-saweria', 'wl-saweria-pill');
};
$('wl-enter').onclick = finishWelcome;
$('wl-skip').onclick = finishWelcome;
$('open-support').onclick = () => openSupportModal(false);
$('welcome-modal').addEventListener('click', (ev) => {
  if (ev.target === $('welcome-modal') && !WL.gate) finishWelcome();
});
window.addEventListener('keydown', (ev) => {
  if (ev.key === 'Escape' && !$('welcome-modal').classList.contains('hidden') && !WL.gate) finishWelcome();
});

async function checkWelcome() {
  let seen = false;
  try {
    seen = localStorage.getItem('aryoclip_welcome_seen') === '1' || localStorage.getItem('klipku_welcome_seen') === '1';
  } catch { /* abaikan */ }
  try {
    const st = S.settingsCache || await api('/settings');
    S.settingsCache = st;
    if (st.settings && st.settings.welcome_seen) seen = true;
  } catch { /* abaikan */ }
  if (!seen) openSupportModal(true);
}

async function init() {
  if (isWeb) {
    document.querySelectorAll('.desktop-only').forEach((node) => node.classList.add('hidden'));
    $('web-keys-note').classList.remove('hidden');
  }
  try { S.B = await K.backendInfo(); } catch (e) { toast(e.message, true); return; }
  if (!S.B) { toast('Mesin app gagal start. Tutup lalu buka lagi AryoClip.', true); return; }
  for (let i = 0; i < 60; i++) {
    try {
      const h = await api('/health');
      S.APP_VERSION = h.app;
      $('ver').textContent = `v${h.app}`;
      await refreshRunNote();
      hooks.loadDashboard?.();
      loadStyles();
      updateMoreSummary();
      pollActive();
      refreshAiStatus();
      checkWelcome();
      if (!isWeb) setTimeout(() => checkAppUpdate(true), 2500);
      return;
    } catch { await new Promise((r) => setTimeout(r, 500)); }
  }
  toast('Mesin app tidak merespons. Buka Pengaturan > Tes mesin.', true);
}

initUiShell();
init();
