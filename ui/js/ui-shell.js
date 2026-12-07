// AryoClip UI Shell: Topbar, Collapsible Sidebar, Mobile Drawer, Quick Search, Notifications & Editor Tabs
import { $, S, api, hooks, isWeb } from './core.js';

const VIEW_META = {
  dashboard: { group: 'Workspace', title: 'Studio Dashboard' },
  create: { group: 'AI Clipping', title: 'AI Clip Studio' },
  thumbnail: { group: 'AI Studio', title: 'AI Thumbnail Studio' },
  discovery: { group: 'Research', title: 'Viral Radar' },
  narrate: { group: 'AI Audio & Voice', title: 'Narasi Video Hening' },
  'voice-studio': { group: 'AI Audio & Voice', title: 'Voice Studio' },
  quote: { group: 'AI Video', title: 'AI Quote Video' },
  'bg-gen': { group: 'AI Video', title: 'AI Background' },
  audio: { group: 'Tools', title: 'Extract Audio' },
  queue: { group: 'System', title: 'Antrian Proses' },
  history: { group: 'Workspace', title: 'Proyek & History' },
  session: { group: 'Proyek', title: 'Detail Proyek & Klip' },
  editor: { group: 'Workspace', title: 'Video & Caption Editor' },
  settings: { group: 'System', title: 'Pengaturan Studio' },
  campaigns: { group: 'Automation', title: 'Campaign Manager' },
  publishing: { group: 'Distribution', title: 'Publishing Center' },
  'social-publisher': { group: 'Distribution', title: 'Social Publisher' },
  analytics: { group: 'Insights', title: 'Analytics' },
  earnings: { group: 'Insights', title: 'Earnings Tracker' },
};

const QUICK_TOOLS = [
  { view: 'dashboard', label: 'Studio Dashboard', cat: 'Workspace' },
  { view: 'create', label: 'AI Clip Studio (Potong Video Viral)', cat: 'AI Clipping' },
  { view: 'quote', label: 'AI Quote Video Generator', cat: 'AI Video' },
  { view: 'bg-gen', label: 'AI Background Generator', cat: 'AI Video' },
  { view: 'voice-studio', label: 'Voice Studio (Multi-Scene TTS)', cat: 'AI Audio' },
  { view: 'narrate', label: 'Narasi Video Hening', cat: 'AI Audio' },
  { view: 'thumbnail', label: 'AI Thumbnail Studio', cat: 'AI Design' },
  { view: 'discovery', label: 'Viral Radar & Channel Watchlist', cat: 'Research' },
  { view: 'audio', label: 'Extract Audio (MP3/WAV)', cat: 'Tools' },
  { view: 'history', label: 'Proyek & History', cat: 'Workspace' },
  { view: 'queue', label: 'Antrian Proses', cat: 'System' },
  { view: 'settings', label: 'Pengaturan AI & Sistem', cat: 'System' },
];

export function updateTopbar(view) {
  const meta = VIEW_META[view] || { group: 'Studio', title: 'AryoClip' };
  const crumb = $('topbar-breadcrumb');
  const title = $('topbar-title');
  if (crumb) crumb.textContent = `AryoClip  /  ${meta.group}`;
  if (title) title.textContent = meta.title;
}

export function closeDrawer() {
  document.body.classList.remove('side-drawer-open');
  const bd = $('side-backdrop');
  if (bd) bd.classList.remove('on');
}

export function openDrawer() {
  document.body.classList.add('side-drawer-open');
  const bd = $('side-backdrop');
  if (bd) bd.classList.add('on');
}

function closeAllDropdowns(exceptId) {
  document.querySelectorAll('.dropdown-menu, #topbar-search-results').forEach((m) => {
    if (!exceptId || m.id !== exceptId) m.classList.add('hidden');
  });
}

function bindDropdown(btnId, menuId) {
  const btn = $(btnId);
  const menu = $(menuId);
  if (!btn || !menu) return;
  btn.addEventListener('click', (ev) => {
    ev.stopPropagation();
    const willOpen = menu.classList.contains('hidden');
    closeAllDropdowns(menuId);
    menu.classList.toggle('hidden', !willOpen);
  });
}

export async function refreshAiStatus() {
  const pill = $('topbar-ai-status');
  const txt = $('topbar-ai-text');
  const moreTxt = $('more-ai-text');
  if (!pill && !moreTxt) return;
  try {
    const st = S.settingsCache || await api('/settings');
    S.settingsCache = st;
    const provider = st?.settings?.provider || 'gemini';
    const hasKey = Boolean(st?.has_key || st?.settings?.api_key_set || st?.ready?.ok);
    const label = hasKey ? `AI Siap (${provider})` : `AI: Cek Key (${provider})`;
    if (pill) {
      pill.classList.remove('ok', 'warn');
      pill.classList.add(hasKey ? 'ok' : 'warn');
    }
    if (txt) txt.textContent = label;
    if (moreTxt) moreTxt.textContent = label;
  } catch {
    if (txt) txt.textContent = 'AI Status';
  }
}

export function syncBgStatus(activeSession, queuedCount) {
  const pill = $('topbar-bg-status');
  const txt = $('topbar-bg-text');
  const notifDot = $('topbar-notif-dot');
  const notifList = $('topbar-notif-list');
  const moreBg = $('more-bg-text');
  if (!pill) return;
  if (activeSession) {
    pill.classList.add('run');
    const lbl = queuedCount > 1 ? `Proses (${queuedCount} antrean)` : 'Sedang memproses…';
    if (txt) txt.textContent = lbl;
    if (moreBg) moreBg.textContent = lbl;
    pill.onclick = () => hooks.openSession?.(activeSession.id);
    if (notifDot) notifDot.classList.remove('hidden');
    if (notifList) {
      notifList.innerHTML = '';
      const item = document.createElement('button');
      item.type = 'button';
      item.className = 'dropdown-item';
      item.innerHTML = `<span><b>Sedang diproses</b><br><small>${(activeSession.title || 'Proyek aktif').slice(0, 38)}</small></span><small>Buka →</small>`;
      item.onclick = () => { closeAllDropdowns(); hooks.openSession?.(activeSession.id); };
      notifList.appendChild(item);
    }
  } else {
    pill.classList.remove('run');
    if (txt) txt.textContent = 'Idle';
    if (moreBg) moreBg.textContent = 'Antrian: Idle';
    pill.onclick = () => hooks.show?.('queue');
    if (notifDot) notifDot.classList.add('hidden');
    if (notifList) {
      notifList.innerHTML = '<div class="hint" style="padding:8px 10px;font-size:12px">Tidak ada proses berjalan saat ini.</div>';
    }
  }
}

function initQuickSearch() {
  const inp = $('topbar-search');
  const box = $('topbar-search-results');
  if (!inp || !box) return;

  const render = (q) => {
    const term = (q || '').trim().toLowerCase();
    const matches = QUICK_TOOLS.filter((t) =>
      !term || t.label.toLowerCase().includes(term) || t.cat.toLowerCase().includes(term)
    ).slice(0, 7);
    box.innerHTML = '';
    if (!matches.length) {
      box.innerHTML = '<div class="hint" style="padding:8px 10px;font-size:12px">Tidak ada menu yang cocok.</div>';
    } else {
      for (const m of matches) {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'topbar-search-item';
        b.innerHTML = `<span>${m.label}</span><small>${m.cat}</small>`;
        b.onclick = () => {
          box.classList.add('hidden');
          inp.value = '';
          hooks.show?.(m.view);
        };
        box.appendChild(b);
      }
    }
    box.classList.remove('hidden');
  };

  inp.addEventListener('focus', () => render(inp.value));
  inp.addEventListener('input', () => render(inp.value));
  window.addEventListener('keydown', (ev) => {
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'k') {
      ev.preventDefault();
      inp.focus();
      inp.select();
    } else if (ev.key === 'Escape') {
      closeAllDropdowns();
      closeDrawer();
    }
  });
}

function initEditorResponsivePanels() {
  const viewEd = $('view-editor');
  const tabs = $('ed-panel-tabs');
  const toggleBtn = $('ed-toggle-panel');
  if (!viewEd) return;

  if (toggleBtn) {
    toggleBtn.addEventListener('click', () => {
      const collapsed = viewEd.classList.toggle('ed-panels-collapsed');
      toggleBtn.textContent = collapsed ? 'Tampilkan Panel' : 'Sembunyikan Panel';
    });
  }

  if (tabs) {
    const panels = Array.from(viewEd.querySelectorAll('.ed-right > .panel'));
    tabs.addEventListener('click', (ev) => {
      const b = ev.target.closest('button[data-panel]');
      if (!b) return;
      tabs.querySelectorAll('button').forEach((x) => x.classList.toggle('on', x === b));
      const idx = b.dataset.panel;
      panels.forEach((p, i) => {
        p.style.display = idx === 'all' || String(i) === idx ? '' : 'none';
      });
    });
  }
}

export function initUiShell() {
  // Restore collapsed sidebar state on desktop
  try {
    if (localStorage.getItem('aryoclip_side_collapsed') === '1') {
      document.body.classList.add('side-collapsed');
    }
  } catch { /* ignore */ }

  // Add tooltips to sidebar nav items automatically
  document.querySelectorAll('.side .nav').forEach((n) => {
    const lbl = n.querySelector('.nav-lbl')?.textContent?.trim() || n.textContent.trim();
    if (lbl && !n.dataset.tip) n.dataset.tip = lbl;
  });

  const collapseBtn = $('side-collapse-btn');
  if (collapseBtn) {
    collapseBtn.addEventListener('click', () => {
      const collapsed = document.body.classList.toggle('side-collapsed');
      try { localStorage.setItem('aryoclip_side_collapsed', collapsed ? '1' : '0'); } catch { /* ignore */ }
    });
  }

  const menuBtn = $('topbar-menu-btn');
  const backdrop = $('side-backdrop');
  if (menuBtn) menuBtn.addEventListener('click', openDrawer);
  if (backdrop) backdrop.addEventListener('click', closeDrawer);

  // Topbar actions
  const aiPill = $('topbar-ai-status');
  if (aiPill) aiPill.addEventListener('click', () => hooks.show?.('settings'));

  const settingsBtn = $('topbar-settings-btn');
  if (settingsBtn) settingsBtn.addEventListener('click', () => hooks.show?.('settings'));

  bindDropdown('topbar-notif-btn', 'topbar-notif-menu');
  bindDropdown('topbar-profile-btn', 'topbar-profile-menu');
  bindDropdown('topbar-more-btn', 'topbar-more-menu');

  const profSettings = $('prof-settings');
  if (profSettings) profSettings.addEventListener('click', () => { closeAllDropdowns(); hooks.show?.('settings'); });
  const profSupport = $('prof-support');
  if (profSupport) profSupport.addEventListener('click', () => { closeAllDropdowns(); $('open-support')?.click(); });
  const moreAi = $('more-ai-btn');
  if (moreAi) moreAi.addEventListener('click', () => { closeAllDropdowns(); hooks.show?.('settings'); });
  const moreBg = $('more-bg-btn');
  if (moreBg) moreBg.addEventListener('click', () => { closeAllDropdowns(); hooks.show?.('queue'); });
  const moreSettings = $('more-settings-btn');
  if (moreSettings) moreSettings.addEventListener('click', () => { closeAllDropdowns(); hooks.show?.('settings'); });

  document.addEventListener('click', (ev) => {
    if (!ev.target.closest('.dropdown-wrap') && !ev.target.closest('.topbar-search-wrap')) {
      closeAllDropdowns();
    }
  });

  // Dashboard Quick Action tiles
  document.querySelectorAll('[data-jump-view]').forEach((btn) => {
    btn.addEventListener('click', () => hooks.show?.(btn.dataset.jumpView));
  });

  initQuickSearch();
  initEditorResponsivePanels();
  updateTopbar('dashboard');
  if (isWeb) {
    const badge = $('prof-mode');
    if (badge) badge.textContent = 'Web Mode';
  }
}

hooks.refreshAiStatus = refreshAiStatus;
hooks.syncBgStatus = syncBgStatus;
