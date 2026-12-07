// Social Publisher UI — Facebook Pages (Feed & Reels) + TikTok Direct Post + Background Worker
import { $, K, el, hooks, toast } from './core.js';

const sp = () => window.aryoclip?.publisher;
let accountsCache = [];
let creatorInfoCache = {};

function switchTab(tab) {
  document.querySelectorAll('.sp-tab').forEach((b) => {
    const on = b.dataset.spTab === tab;
    b.classList.toggle('pri', on);
    b.classList.toggle('ghost', !on);
  });
  document.querySelectorAll('.sp-panel').forEach((p) => {
    p.classList.toggle('hidden', p.dataset.spPanel !== tab);
  });
}

document.querySelectorAll('.sp-tab').forEach((b) => {
  b.addEventListener('click', () => switchTab(b.dataset.spTab));
});

function fmtLocal(iso) {
  if (!iso) return '—';
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString();
}

async function refreshServiceStatus() {
  const pub = sp();
  const badge = $('sp-svc-badge');
  const detail = $('sp-svc-detail');
  if (!pub) {
    badge.textContent = 'Worker: Desktop Tauri diperlukan';
    detail.textContent = 'Mode web tidak mengelola proses OS lokal.';
    return;
  }
  try {
    const st = await pub.serviceStatus();
    if (st.running) {
      badge.textContent = `Worker: Running (PID ${st.pid})`;
      detail.textContent = `Aktif di PID ${st.pid}, port IPC ${st.port}, mulai ${fmtLocal(st.started_at)}. Berjalan independen meski jendela ditutup.`;
    } else if (st.installed) {
      badge.textContent = 'Worker: Stopped';
      detail.textContent = `Binary worker ditemukan (${st.worker_binary_path}), saat ini tidak berjalan.`;
    } else {
      badge.textContent = 'Worker: Not Installed';
      detail.textContent = 'Binary aryoclip-worker belum ditemukan di sebelah executable.';
    }
    if ($('sp-set-startup')) $('sp-set-startup').checked = Boolean(st.startup_enabled);
  } catch (e) {
    badge.textContent = 'Worker: Error';
    detail.textContent = e.message || String(e);
  }
}

async function refreshOverview() {
  const pub = sp();
  if (!pub) return;
  const ov = await pub.overview();
  const kpis = $('sp-kpis');
  kpis.replaceChildren(
    kpiCard('Akun Terhubung', ov.connected_accounts),
    kpiCard('Terjadwal', ov.scheduled_targets),
    kpiCard('Aktif / Antrean', ov.queued_or_active_targets),
    kpiCard('Berhasil Publish', ov.published_targets),
    kpiCard('Perlu Perhatian', ov.failed_or_attention_targets),
  );
  const fbCap = await pub.facebookPersonalCapability();
  $('sp-fb-personal-note').textContent = `Facebook Personal Profile: ${fbCap.state.toUpperCase()} — ${fbCap.reason}`;
  $('sp-cap-summary').replaceChildren(
    el('div', { class: 'dash-item' }, el('strong', {}, 'Facebook Pages'), el('span', { class: 'hint' }, 'Feed Video & Reels via Meta Graph API')),
    el('div', { class: 'dash-item' }, el('strong', {}, 'Facebook Personal Profile'), el('span', { class: 'hint' }, `${fbCap.state.toUpperCase()} — ${fbCap.reason}`)),
    el('div', { class: 'dash-item' }, el('strong', {}, 'TikTok Direct Post'), el('span', { class: 'hint' }, 'Content Posting API v2 (video.publish) dengan creator_info & consent')),
  );
}

function kpiCard(label, val) {
  return el('div', { class: 'block' }, el('div', { class: 'hint' }, label), el('div', { style: 'font-size:24px;font-weight:600;margin-top:4px' }, String(val)));
}

async function refreshAccounts() {
  const pub = sp();
  if (!pub) return;
  accountsCache = await pub.listAccounts();
  const list = $('sp-accounts-list');
  const targetBox = $('sp-target-accounts');

  if (!accountsCache.length) {
    list.replaceChildren(el('p', { class: 'hint' }, 'Belum ada akun terhubung.'));
    targetBox.replaceChildren(el('p', { class: 'hint' }, 'Hubungkan akun di tab Accounts terlebih dahulu.'));
    return;
  }

  list.replaceChildren(
    ...accountsCache.map((a) =>
      el(
        'div',
        { class: 'dash-item row between' },
        el(
          'div',
          {},
          el('strong', {}, `${a.display_name} (${a.platform} · ${a.account_type})`),
          el('div', { class: 'hint' }, `Status: ${a.connection_status} | Capability: ${a.capability_state} | Token: ${a.token_health} | Scopes: ${a.granted_scopes || '—'}`),
          a.capability_reason ? el('div', { class: 'hint' }, a.capability_reason) : null,
        ),
        el(
          'button',
          {
            class: 'ghost sm',
            type: 'button',
            onclick: async () => {
              await pub.disconnectAccount(a.id);
              toast('Akun diputuskan');
              await refreshAll();
            },
          },
          'Disconnect',
        ),
      ),
    ),
  );

  targetBox.replaceChildren(
    ...accountsCache.map((a) => {
      const disabled = a.capability_state === 'not_supported' || a.capability_state === 'disabled_pending_approval' || a.connection_status !== 'connected';
      const cb = el('input', { type: 'checkbox', class: 'sp-target-cb', 'data-acc-id': a.id, 'data-plat': a.platform, disabled });
      return el(
        'label',
        { class: 'dash-item row between', style: disabled ? 'opacity:0.55' : '' },
        el('span', { class: 'row', style: 'gap:8px' }, cb, el('strong', {}, a.display_name), el('span', { class: 'hint' }, `${a.platform} (${a.capability_state})`)),
        disabled ? el('span', { class: 'hint' }, a.capability_reason || a.connection_status) : null,
      );
    }),
  );
}

async function refreshJobsAndLogs() {
  const pub = sp();
  if (!pub) return;
  const jobs = await pub.listJobs(100);
  const logs = await pub.listLogs(null, null, 40);

  const qList = $('sp-queue-list');
  const cList = $('sp-calendar-list');
  const hList = $('sp-history-list');

  const activeJobs = jobs.filter((j) => !['PUBLISHED', 'FAILED', 'CANCELLED', 'PARTIAL_SUCCESS'].includes(j.overall_status));
  const schedJobs = jobs.filter((j) => j.scheduled_at && ['SCHEDULED', 'QUEUED'].includes(j.overall_status));
  const histJobs = jobs.filter((j) => ['PUBLISHED', 'FAILED', 'CANCELLED', 'PARTIAL_SUCCESS', 'AUTH_REQUIRED', 'NEEDS_USER_ACTION'].includes(j.overall_status));

  qList.replaceChildren(...(activeJobs.length ? activeJobs.map((j) => renderJobCard(j, pub)) : [el('p', { class: 'hint' }, 'Tidak ada antrean aktif.')]));
  cList.replaceChildren(...(schedJobs.length ? schedJobs.map((j) => renderJobCard(j, pub)) : [el('p', { class: 'hint' }, 'Belum ada jadwal publish.')]));
  hList.replaceChildren(...(histJobs.length ? histJobs.map((j) => renderJobCard(j, pub)) : [el('p', { class: 'hint' }, 'Belum ada riwayat publish.')]));

  $('sp-logs-list').replaceChildren(
    ...(logs.length
      ? logs.map((l) =>
          el('div', { class: 'dash-item' }, el('span', { class: 'hint' }, `[${fmtLocal(l.created_at)}] [${l.level.toUpperCase()}] ${l.event_type}: `), el('span', {}, l.message)),
        )
      : [el('p', { class: 'hint' }, 'Belum ada log.')]),
  );
}

function renderJobCard(j, pub) {
  return el(
    'div',
    { class: 'block mt' },
    el('div', { class: 'row between' }, el('strong', {}, `${j.title || '(Tanpa Judul)'} — ${j.overall_status}`), el('span', { class: 'hint' }, j.scheduled_at ? `Jadwal: ${fmtLocal(j.scheduled_at)} (UTC: ${j.scheduled_at})` : `Dibuat: ${fmtLocal(j.created_at)}`)),
    el(
      'div',
      { class: 'dash-list mt' },
      ...j.targets.map((t) =>
        el(
          'div',
          { class: 'dash-item row between', style: 'flex-wrap:wrap;gap:8px' },
          el(
            'div',
            {},
            el('strong', {}, `${t.account_name || t.account_id} [${t.target_type}]`),
            el('div', { class: 'hint' }, `Status: ${t.status} | Attempts: ${t.attempts}/${t.max_attempts}${t.provider_post_id ? ` | Post ID: ${t.provider_post_id}` : ''}`),
            t.last_error ? el('div', { class: 'hint', style: 'color:#ff8a8a' }, t.last_error) : null,
          ),
          el(
            'div',
            { class: 'row', style: 'gap:6px' },
            t.provider_post_url
              ? el('button', { class: 'ghost sm', type: 'button', onclick: () => K?.openExternal(t.provider_post_url) }, 'Buka Post')
              : null,
            t.status !== 'PUBLISHED'
              ? el('button', { class: 'ghost sm', type: 'button', onclick: async () => { await pub.targetAction(t.id, 'retry'); await refreshJobsAndLogs(); } }, 'Retry')
              : null,
            ['QUEUED', 'SCHEDULED', 'RETRY_WAIT'].includes(t.status)
              ? el('button', { class: 'ghost sm', type: 'button', onclick: async () => { await pub.targetAction(t.id, 'pause'); await refreshJobsAndLogs(); } }, 'Pause')
              : null,
            t.status !== 'PUBLISHED' && t.status !== 'CANCELLED'
              ? el('button', { class: 'ghost sm', type: 'button', onclick: async () => { await pub.targetAction(t.id, 'cancel'); await refreshJobsAndLogs(); } }, 'Cancel')
              : null,
          ),
        ),
      ),
    ),
  );
}

async function loadSocialOAuthConfig() {
  const pub = sp();
  if (!pub) return;
  try {
    const fbCfg = await pub.getOAuthConfig('facebook');
    if ($('sp-fb-client-id')) $('sp-fb-client-id').value = fbCfg.client_id || '';
    const ttCfg = await pub.getOAuthConfig('tiktok');
    if ($('sp-tt-client-id')) $('sp-tt-client-id').value = ttCfg.client_id || '';
  } catch (_) {}
}

async function refreshSettings() {
  const pub = sp();
  if (!pub) return;
  const s = await pub.getSettings();
  $('sp-set-graph-ver').value = s.graph_api_version || 'v22.0';
  $('sp-set-concurrency').value = s.worker_concurrency ?? 2;
  $('sp-set-tt-audit').value = s.tiktok_audit_status || 'unaudited_private_only';
  $('sp-set-broker-url').value = s.oauth_broker_url || '';
  $('sp-set-startup').checked = Boolean(s.startup_opt_in);
  await loadSocialOAuthConfig();
}

async function refreshAll() {
  await Promise.all([refreshServiceStatus(), refreshOverview(), refreshAccounts(), refreshJobsAndLogs(), refreshSettings()]);
}

$('sp-refresh-all')?.addEventListener('click', refreshAll);
$('sp-svc-start')?.addEventListener('click', async () => {
  try {
    await sp().startService();
    toast('Background worker dijalankan');
    await refreshServiceStatus();
  } catch (e) { toast(e.message || String(e), true); }
});
$('sp-svc-stop')?.addEventListener('click', async () => {
  try {
    await sp().stopService();
    toast('Background worker dihentikan');
    await refreshServiceStatus();
  } catch (e) { toast(e.message || String(e), true); }
});

$('sp-oauth-fb')?.addEventListener('click', async () => {
  try {
    const res = await sp().startOAuth('facebook');
    K?.openExternal(res.auth_url);
    toast('Selesaikan otorisasi Facebook di browser Anda');
  } catch (e) { toast(e.message || String(e), true); }
});

$('sp-oauth-tt')?.addEventListener('click', async () => {
  try {
    const res = await sp().startOAuth('tiktok');
    K?.openExternal(res.auth_url);
    toast('Selesaikan otorisasi TikTok di browser Anda');
  } catch (e) { toast(e.message || String(e), true); }
});

$('sp-pick-video')?.addEventListener('click', async () => {
  const path = await K?.pickVideo();
  if (path) {
    $('sp-video-path').value = typeof path === 'string' ? path : (path.name || '');
    const v = $('sp-video-preview');
    if (v) v.classList.add('hidden');
  }
});

$('sp-tt-load-info')?.addEventListener('click', async () => {
  const checked = [...document.querySelectorAll('.sp-target-cb:checked')].find((c) => c.dataset.plat === 'tiktok');
  if (!checked) return toast('Centang akun TikTok terlebih dahulu', true);
  try {
    const info = await sp().fetchTiktokCreatorInfo(checked.dataset.accId);
    creatorInfoCache[checked.dataset.accId] = info;
    $('sp-tt-creator-meta').textContent = `Creator: ${info.creator_nickname} (@${info.creator_username}) | Max durasi: ${info.max_video_post_duration_sec}s`;
    const sel = $('sp-tt-privacy');
    sel.replaceChildren(...info.privacy_level_options.map((opt) => el('option', { value: opt }, opt)));
    $('sp-tt-no-comment').disabled = info.comment_disabled;
    $('sp-tt-no-duet').disabled = info.duet_disabled;
    $('sp-tt-no-stitch').disabled = info.stitch_disabled;
  } catch (e) { toast(e.message || String(e), true); }
});

async function submitPost(saveAsDraft) {
  const pub = sp();
  if (!pub) return;
  const videoPath = $('sp-video-path').value.trim();
  if (!videoPath) return toast('Pilih file video terlebih dahulu', true);

  const selected = [...document.querySelectorAll('.sp-target-cb:checked')];
  if (!selected.length) return toast('Pilih minimal satu akun tujuan', true);

  const targets = selected.map((cb) => {
    const plat = cb.dataset.plat;
    if (plat === 'facebook') {
      return {
        account_id: cb.dataset.accId,
        target_type: $('sp-fb-target-type').value,
        platform_options: {},
        user_consent_confirmed: true,
        is_aigc: false,
      };
    }
    return {
      account_id: cb.dataset.accId,
      target_type: 'tiktok_direct_post',
      platform_options: {
        privacy_level: $('sp-tt-privacy').value || 'SELF_ONLY',
        disable_comment: $('sp-tt-no-comment').checked,
        disable_duet: $('sp-tt-no-duet').checked,
        disable_stitch: $('sp-tt-no-stitch').checked,
      },
      user_consent_confirmed: $('sp-tt-consent').checked,
      is_aigc: $('sp-tt-aigc').checked,
    };
  });

  const schedLocal = $('sp-sched-at').value;
  const scheduled_at = schedLocal ? new Date(schedLocal).toISOString().replace(/\.\d{3}Z$/, 'Z') : null;
  const hashtags = $('sp-hashtags').value.split(',').map((s) => s.trim()).filter(Boolean);

  try {
    await pub.createJob({
      clip_id: null,
      title: $('sp-title').value.trim(),
      caption: $('sp-caption').value.trim(),
      hashtags,
      video_path: videoPath,
      thumbnail_path: null,
      priority: 0,
      scheduled_at,
      timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
      catch_up_policy: $('sp-catchup').value,
      save_as_draft: saveAsDraft,
      targets,
    });
    toast(saveAsDraft ? 'Draft tersimpan' : 'Job publish dibuat');
    await refreshJobsAndLogs();
    switchTab(saveAsDraft ? 'queue' : (scheduled_at ? 'calendar' : 'queue'));
  } catch (e) { toast(e.message || String(e), true); }
}

$('sp-submit-draft')?.addEventListener('click', () => submitPost(true));
$('sp-submit-publish')?.addEventListener('click', () => submitPost(false));

$('sp-save-settings')?.addEventListener('click', async () => {
  const pub = sp();
  try {
    await pub.updateSetting('graph_api_version', $('sp-set-graph-ver').value.trim() || 'v22.0');
    await pub.updateSetting('worker_concurrency', Number($('sp-set-concurrency').value) || 2);
    await pub.updateSetting('tiktok_audit_status', $('sp-set-tt-audit').value);
    await pub.updateSetting('oauth_broker_url', $('sp-set-broker-url').value.trim());
    await pub.updateSetting('startup_opt_in', $('sp-set-startup').checked);
    toast('Pengaturan Social Publisher disimpan');
    await refreshServiceStatus();
  } catch (e) { toast(e.message || String(e), true); }
});

$('sp-save-fb-creds')?.addEventListener('click', async () => {
  try {
    await sp().saveOAuthCredentials('facebook', $('sp-fb-client-id').value, $('sp-fb-client-secret').value || null);
    $('sp-fb-client-secret').value = '';
    toast('Kredensial Facebook disimpan di OS Credential Manager');
  } catch (e) { toast(e.message || String(e), true); }
});

$('sp-save-tt-creds')?.addEventListener('click', async () => {
  try {
    await sp().saveOAuthCredentials('tiktok', $('sp-tt-client-id').value, $('sp-tt-client-secret').value || null);
    $('sp-tt-client-secret').value = '';
    toast('Kredensial TikTok disimpan di OS Credential Manager');
  } catch (e) { toast(e.message || String(e), true); }
});

$('sp-open-settings-oauth')?.addEventListener('click', () => {
  hooks.show?.('settings');
  setTimeout(() => $('panel-social-oauth')?.scrollIntoView({ behavior: 'smooth', block: 'start' }), 60);
});

hooks.loadSocialOAuthSettings = loadSocialOAuthConfig;
hooks.loadSocialPublisher = refreshAll;
