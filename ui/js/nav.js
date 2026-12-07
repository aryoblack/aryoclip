import { $, S, api, hooks, overallPct } from './core.js';
import { closeDrawer, syncBgStatus, updateTopbar } from './ui-shell.js';

export function show(view) {
  document.querySelectorAll('.view').forEach((v) => v.classList.toggle('on', v.id === `view-${view}`));
  const navKey = view === 'session' || view === 'editor' ? 'history' : view;
  document.querySelectorAll('.nav').forEach((n) => {
    const on = n.dataset.view === navKey;
    n.classList.toggle('on', on);
    if (on) n.setAttribute('aria-current', 'page'); else n.removeAttribute('aria-current');
  });
  if (view !== 'session' && view !== 'editor') {
    if (S.es) { S.es.close(); S.es = null; }
    if (S.RUN.timer) { clearInterval(S.RUN.timer); S.RUN.timer = null; }
  }
  if (view !== 'editor') { const v = $('ed-video'); if (v) v.pause(); }
  if (view === 'dashboard') hooks.loadDashboard?.();
  if (view === 'discovery') hooks.loadDiscovery?.();
  if (view === 'narrate') hooks.loadNarrate?.();
  if (view === 'voice-studio') hooks.loadVoiceStudio?.();
  if (view === 'quote') hooks.loadQuoteVideo?.();
  if (view === 'bg-gen') hooks.loadBackgroundGenerator?.();
  if (view === 'campaigns') hooks.loadCampaigns?.();
  if (view === 'publishing') hooks.loadPublishing?.();
  if (view === 'social-publisher') hooks.loadSocialPublisher?.();
  if (view === 'thumbnail') hooks.loadThumbnailStudio?.();
  if (view === 'analytics') hooks.loadAnalytics?.();
  if (view === 'earnings') hooks.loadEarnings?.();
  if (view === 'queue') hooks.loadQueue?.();
  if (view === 'history') hooks.loadHistory?.();
  if (view === 'settings') { hooks.loadSettings?.(); hooks.loadYoutubeStatus?.(); hooks.loadAcSettings?.(); hooks.loadSocialOAuthSettings?.(); }
  if (view === 'create') hooks.refreshRunNote?.();
  updateTopbar(view);
  closeDrawer();
  document.querySelector('main').scrollTop = 0;
}

let activeTimer = null;
export async function pollActive() {
  clearTimeout(activeTimer);
  let res = {};
  try { res = await api('/active'); } catch { /* abaikan */ }
  const a = res.session || null;
  const box = $('active-job');
  box.classList.toggle('hidden', !a);
  syncBgStatus(a, res.queued_count || 0);
  S.ACTIVE_ID = a ? a.id : null;
  if (a) {
    const pct = a.id === S.current && S.RUN.stage
      ? Math.floor(overallPct(S.RUN.stage, S.RUN.pct))
      : Math.floor(overallPct(a.stage, a.pct));
    $('aj-pct').textContent = `${pct}%`;
    $('aj-bar').style.width = `${pct}%`;
    $('aj-title').textContent = a.title || a.source_url || 'Video';
    const lbl = box.querySelector('.aj-label');
    if (lbl) lbl.textContent = res.queued_count > 1 ? `Antrean (${res.queued_count})` : 'Sedang diproses';
    box.onclick = () => hooks.openSession?.(a.id);
    activeTimer = setTimeout(pollActive, 2000);
  }
}

document.querySelectorAll('.nav').forEach((n) => n.addEventListener('click', () => show(n.dataset.view)));

hooks.show = show;
hooks.pollActive = pollActive;
