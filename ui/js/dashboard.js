import { $, RUNNING, STAGE_LABEL, api, el, fmtDur, hooks, toast } from './core.js';

function statusBadge(status) {
  const isRun = RUNNING.includes(status);
  const cls = status === 'done'
    ? 'badge-pill ok'
    : status === 'error'
      ? 'badge-pill bad'
      : isRun
        ? 'badge-pill run'
        : 'badge-pill';
  return el('span', { class: cls }, STAGE_LABEL[status] || status || '-');
}

function renderEmpty(text, ctaLabel, ctaView) {
  return el(
    'div',
    { class: 'empty-state' },
    el('p', {}, text),
    ctaLabel ? el('button', { class: 'ghost sm', type: 'button', onclick: () => hooks.show?.(ctaView) }, ctaLabel) : null,
  );
}

export async function loadDashboard() {
  const kpiBox = $('dash-kpis');
  const projBox = $('dash-projects');
  const expBox = $('dash-exports');
  if (!kpiBox || !projBox || !expBox) return;

  try {
    const data = await api('/dashboard');
    const st = data.stats || {};
    const kpis = [
      { label: 'Total Proyek', val: st.total_projects ?? 0, sub: 'Sesi clipping tersimpan' },
      { label: 'Klip Dihasilkan', val: st.total_clips ?? 0, sub: 'Momen AI & manual' },
      { label: 'Ekspor Selesai', val: st.total_exports ?? 0, sub: 'Video siap publikasi' },
      { label: 'Antrian Aktif', val: st.active_jobs ?? 0, sub: 'Sedang diproses saat ini' },
    ];
    kpiBox.replaceChildren(
      ...kpis.map((k) =>
        el(
          'div',
          { class: 'kpi-card' },
          el('span', { class: 'kpi-lbl' }, k.label),
          el('b', { class: 'kpi-val tnum' }, String(k.val)),
          el('small', { class: 'kpi-sub' }, k.sub),
        ),
      ),
    );

    const badge = $('queue-badge');
    if (badge) {
      const n = st.active_jobs || 0;
      badge.textContent = String(n);
      badge.classList.toggle('hidden', n <= 0);
    }

    const projects = data.recent_projects || [];
    if (!projects.length) {
      projBox.replaceChildren(renderEmpty('Belum ada proyek. Mulai buat klip pertamamu.', 'Buat Klip Baru', 'create'));
    } else {
      projBox.replaceChildren(
        ...projects.map((p) =>
          el(
            'button',
            {
              class: 'dash-row',
              type: 'button',
              onclick: () => hooks.openSession?.(p.id),
            },
            el(
              'div',
              { class: 'grow min0' },
              el('div', { class: 'dash-row-title clamp1' }, p.title || 'Proyek tanpa judul'),
              el(
                'div',
                { class: 'dash-row-meta' },
                `${p.clip_count || 0} klip`,
                p.duration ? ` · ${fmtDur(p.duration)}` : '',
              ),
            ),
            statusBadge(p.status),
          ),
        ),
      );
    }

    const exportsList = data.recent_exports || [];
    if (!exportsList.length) {
      expBox.replaceChildren(renderEmpty('Belum ada riwayat ekspor video.', null, null));
    } else {
      expBox.replaceChildren(
        ...exportsList.map((x) =>
          el(
            'button',
            {
              class: 'dash-row',
              type: 'button',
              onclick: () => (x.session_id ? hooks.openSession?.(x.session_id) : null),
            },
            el(
              'div',
              { class: 'grow min0' },
              el('div', { class: 'dash-row-title clamp1' }, x.clip_title || x.session_title || `Klip #${x.clip_id}`),
              el(
                'div',
                { class: 'dash-row-meta' },
                `${x.format || '-'} · ${x.resolution || '-'}`,
              ),
            ),
            statusBadge(x.status),
          ),
        ),
      );
    }
  } catch (err) {
    toast(err.message || 'Gagal memuat dashboard', true);
  }
}

$('dash-new-btn')?.addEventListener('click', () => hooks.show?.('create'));
$('dash-queue-btn')?.addEventListener('click', () => hooks.show?.('queue'));
$('dash-settings-btn')?.addEventListener('click', () => hooks.show?.('settings'));

hooks.loadDashboard = loadDashboard;
