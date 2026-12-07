import { $, RUNNING, STAGE_LABEL, api, el, hooks, overallPct, toast } from './core.js';

let queueTimer = null;

function badgeFor(status) {
  const isRun = RUNNING.includes(status) || status === 'running';
  const cls = status === 'done'
    ? 'badge-pill ok'
    : status === 'error'
      ? 'badge-pill bad'
      : isRun
        ? 'badge-pill run'
        : 'badge-pill';
  return el('span', { class: cls }, STAGE_LABEL[status] || status || '-');
}

async function cancelSession(sid) {
  try {
    await api(`/sessions/${sid}/cancel`, { method: 'POST' });
    toast('Proses dibatalkan');
    loadQueue();
  } catch (err) {
    toast(err.message || 'Gagal membatalkan', true);
  }
}

async function retrySession(sid) {
  try {
    await api(`/sessions/${sid}/retry`, { method: 'POST' });
    toast('Menjalankan ulang proyek');
    loadQueue();
  } catch (err) {
    toast(err.message || 'Gagal mengulang', true);
  }
}

export async function loadQueue() {
  clearTimeout(queueTimer);
  const sessBox = $('queue-sessions');
  const expBox = $('queue-exports');
  const acBox = $('queue-autoclipper');
  if (!sessBox || !expBox) return;

  try {
    const [data, acData] = await Promise.all([
      api('/queue'),
      api('/api/autoclipper/v1/jobs?limit=30').catch(() => ({ jobs: [] })),
    ]);
    const sessions = data.sessions || [];
    const exportsList = data.exports || [];
    const acJobs = acData.jobs || [];

    const activeCount =
      sessions.filter((s) => RUNNING.includes(s.status)).length +
      exportsList.filter((e) => e.status === 'queued' || e.status === 'running').length +
      acJobs.filter((j) => j.status === 'pending' || j.status === 'running' || j.status === 'retry_wait').length;

    const badge = $('queue-badge');
    if (badge) {
      badge.textContent = String(activeCount);
      badge.classList.toggle('hidden', activeCount <= 0);
    }

    if (!sessions.length) {
      sessBox.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada antrian pemrosesan video.')));
    } else {
      sessBox.replaceChildren(
        ...sessions.map((s) => {
          const isRun = RUNNING.includes(s.status);
          const pct = s.status === 'done' ? 100 : Math.floor(overallPct(s.status, s.progress || 0));
          const actions = el('div', { class: 'row' });
          if (isRun) {
            actions.append(el('button', { class: 'ghost sm', type: 'button', onclick: () => cancelSession(s.id) }, 'Batal'));
          } else if (s.status === 'error' || s.status === 'cancelled') {
            actions.append(el('button', { class: 'ghost sm', type: 'button', onclick: () => retrySession(s.id) }, 'Coba Lagi'));
          }
          actions.append(el('button', { class: 'ghost sm', type: 'button', onclick: () => hooks.openSession?.(s.id) }, 'Buka'));

          return el(
            'div',
            { class: 'queue-item' },
            el(
              'div',
              { class: 'row between' },
              el('b', { class: 'clamp1' }, s.title || `Proyek ${s.id.slice(0, 6)}`),
              badgeFor(s.status),
            ),
            el(
              'div',
              { class: 'queue-meta' },
              el('span', {}, s.stage_label || STAGE_LABEL[s.status] || s.status),
              el('span', { class: 'tnum' }, `${pct}%`),
            ),
            el('div', { class: 'meter' }, el('span', { style: `width:${pct}%` })),
            s.error ? el('div', { class: 'queue-err' }, s.error) : null,
            actions,
          );
        }),
      );
    }

    if (!exportsList.length) {
      expBox.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada antrian ekspor klip.')));
    } else {
      expBox.replaceChildren(
        ...exportsList.map((e) => {
          const pct = e.status === 'done' ? 100 : Math.floor(e.progress || 0);
          return el(
            'div',
            { class: 'queue-item' },
            el(
              'div',
              { class: 'row between' },
              el('b', { class: 'clamp1' }, e.clip_title || `Klip #${e.clip_id}`),
              badgeFor(e.status),
            ),
            el(
              'div',
              { class: 'queue-meta' },
              el('span', {}, e.stage_label || e.status),
              el('span', { class: 'tnum' }, `${pct}%`),
            ),
            el('div', { class: 'meter' }, el('span', { style: `width:${pct}%` })),
            e.error ? el('div', { class: 'queue-err' }, e.error) : null,
            e.session_id
              ? el('div', { class: 'row' }, el('button', { class: 'ghost sm', type: 'button', onclick: () => hooks.openSession?.(e.session_id) }, 'Buka Proyek'))
              : null,
          );
        }),
      );
    }

    if (acBox) {
      if (!acJobs.length) {
        acBox.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada job AI Auto Clipper di antrean.')));
      } else {
        acBox.replaceChildren(
          ...acJobs.map((j) => {
            const pct = j.status === 'completed' ? 100 : Math.floor(j.progress || 0);
            const isActive = j.status === 'pending' || j.status === 'running' || j.status === 'retry_wait';
            const actRow = el('div', { class: 'row' });
            if (isActive) {
              actRow.append(
                el('button', {
                  class: 'ghost sm',
                  type: 'button',
                  onclick: async () => {
                    await api(`/api/autoclipper/v1/jobs/${j.id}/cancel`, { method: 'POST' });
                    toast('Job Auto Clipper dibatalkan');
                    loadQueue();
                  },
                }, 'Batal'),
              );
            } else if (j.status === 'failed' || j.status === 'cancelled') {
              actRow.append(
                el('button', {
                  class: 'ghost sm',
                  type: 'button',
                  onclick: async () => {
                    await api(`/api/autoclipper/v1/jobs/${j.id}/retry`, { method: 'POST' });
                    toast('Job Auto Clipper dijadwalkan ulang');
                    loadQueue();
                  },
                }, 'Retry'),
              );
            }
            const pillCls = j.status === 'completed' ? 'badge-pill ok' : j.status === 'failed' ? 'badge-pill bad' : isActive ? 'badge-pill run' : 'badge-pill';
            return el(
              'div',
              { class: 'queue-item' },
              el(
                'div',
                { class: 'row between' },
                el('b', { class: 'clamp1' }, `${j.job_type}${j.campaign_name ? ' · ' + j.campaign_name : ''}`),
                el('span', { class: pillCls }, j.status),
              ),
              el(
                'div',
                { class: 'queue-meta' },
                el('span', {}, j.current_step || j.status),
                el('span', { class: 'tnum' }, `${pct}%`),
              ),
              el('div', { class: 'meter' }, el('span', { style: `width:${pct}%` })),
              j.last_error ? el('div', { class: 'queue-err' }, j.last_error) : null,
              actRow,
            );
          }),
        );
      }
    }

    const view = $('view-queue');
    if (activeCount > 0 && view && view.classList.contains('on')) {
      queueTimer = setTimeout(loadQueue, 1500);
    }
  } catch (err) {
    toast(err.message || 'Gagal memuat antrian', true);
  }
}

$('queue-refresh')?.addEventListener('click', loadQueue);

hooks.loadQueue = loadQueue;
