import { $, K, api, el, fmtDur, hooks, toast } from './core.js';

let currentNiche = 'trending_id';
let nichesLoaded = false;
const selectedUrls = new Set();

function fmtViews(n) {
  if (!n) return '';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M views`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K views`;
  return `${n} views`;
}

function updateSelectedBar() {
  const btn = $('disc-queue-selected');
  if (!btn) return;
  const count = selectedUrls.size;
  btn.textContent = count > 0 ? `Proses Terpilih (${count})` : 'Proses Terpilih';
  btn.disabled = count === 0;
}

async function queueUrls(urls) {
  if (!urls || !urls.length) return;
  try {
    const res = await api('/discovery/queue', {
      method: 'POST',
      body: {
        urls,
        format: $('disc-format')?.value || 'face916',
        resolution: '1080p',
        clip_count: 5,
        clip_duration: '30-60',
        subtitle_on: true,
      },
    });
    selectedUrls.clear();
    updateSelectedBar();
    document.querySelectorAll('.disc-check').forEach((c) => { c.checked = false; });
    hooks.pollActive?.();
    const count = (res.session_ids || []).length || urls.length;
    toast(`${count} video masuk antrian klip!`);
    hooks.show?.('queue');
  } catch (err) {
    toast(err.message || 'Gagal mengirim ke antrian', true);
  }
}

async function deleteNiche(nid) {
  try {
    await api(`/discovery/niches/${encodeURIComponent(nid)}`, { method: 'DELETE' });
    if (currentNiche === nid) currentNiche = 'trending_id';
    nichesLoaded = false;
    await loadNiches();
    loadTrending(false);
    toast('Niche kustom dihapus');
  } catch (err) {
    toast(err.message || 'Gagal menghapus niche', true);
  }
}

async function loadNiches() {
  if (nichesLoaded) return;
  const box = $('disc-niches');
  if (!box) return;
  try {
    const data = await api('/discovery/niches');
    const niches = data.niches || [];
    box.replaceChildren(
      ...niches.map((n) => {
        const pill = el(
          'button',
          {
            type: 'button',
            class: n.id === currentNiche ? 'disc-pill on' : 'disc-pill',
            'data-niche': n.id,
            title: n.query,
            onclick: () => {
              currentNiche = n.id;
              if ($('disc-q')) $('disc-q').value = '';
              box.querySelectorAll('.disc-pill').forEach((b) => b.classList.toggle('on', b.dataset.niche === n.id));
              loadTrending(false);
            },
          },
          n.label,
        );
        if (!n.builtin) {
          pill.append(
            el(
              'span',
              {
                style: 'margin-left:6px;opacity:0.75;font-weight:700',
                title: 'Hapus niche kustom',
                onclick: (ev) => {
                  ev.stopPropagation();
                  deleteNiche(n.id);
                },
              },
              '×',
            ),
          );
        }
        return pill;
      }),
    );
    nichesLoaded = true;
  } catch { /* abaikan */ }
}

export async function loadDiscovery(refresh = false) {
  await loadNiches();
  await loadTrending(refresh);
}

let _discReqId = 0;

async function loadTrending(refresh = false) {
  const grid = $('disc-grid');
  if (!grid) return;
  const reqId = ++_discReqId;
  grid.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Mencari video sesuai niche…')));
  selectedUrls.clear();
  updateSelectedBar();

  const q = ($('disc-q')?.value || '').trim();
  const minDur = $('disc-mindur')?.value || '180';
  const clippable = $('disc-clippable')?.checked !== false;
  const params = new URLSearchParams({
    niche: currentNiche,
    q,
    limit: '12',
    min_dur: minDur,
    clippable_only: clippable ? '1' : '0',
    refresh: refresh ? '1' : '0',
  });

  try {
    const data = await api(`/discovery/trending?${params.toString()}`);
    if (reqId !== _discReqId) return;
    const items = data.items || [];
    if (!items.length) {
      grid.replaceChildren(
        el('div', { class: 'empty-state' }, el('p', {}, 'Tidak ada video yang cocok dengan filter ini. Coba kata kunci lain atau turunkan batas durasi.')),
      );
      return;
    }

    grid.replaceChildren(
      ...items.map((item) => {
        const cb = el('input', {
          type: 'checkbox',
          class: 'disc-check',
          'aria-label': `Pilih ${item.title}`,
          onchange: () => {
            if (cb.checked) selectedUrls.add(item.url);
            else selectedUrls.delete(item.url);
            updateSelectedBar();
          },
        });
        return el(
          'div',
          { class: 'disc-card' },
          el(
            'div',
            { class: 'disc-thumb-wrap' },
            item.thumbnail
              ? el('img', {
                  class: 'disc-thumb',
                  src: item.thumbnail,
                  alt: item.title,
                  loading: 'lazy',
                  referrerpolicy: 'no-referrer',
                  onerror: (ev) => {
                    const img = ev.currentTarget;
                    if (!img.dataset.fb && item.id) {
                      img.dataset.fb = '1';
                      img.src = `https://i.ytimg.com/vi/${item.id}/mqdefault.jpg`;
                    } else {
                      img.style.display = 'none';
                    }
                  },
                })
              : el('div', { class: 'disc-thumb' }),
            el('span', { class: 'disc-score' }, item.clippable ? `CC BY · Viral ${item.viral_score}` : `Viral ${item.viral_score}`),
            item.duration_s ? el('span', { class: 'disc-dur tnum' }, fmtDur(item.duration_s)) : null,
            el('label', { class: 'disc-pick', title: 'Pilih untuk antrian batch' }, cb),
          ),
          el(
            'div',
            { class: 'disc-body' },
            el('div', { class: 'disc-title', title: item.title }, item.title),
            el(
              'div',
              { class: 'disc-meta clamp1' },
              item.channel,
              item.view_count ? ` · ${fmtViews(item.view_count)}` : '',
            ),
            el('div', { class: 'disc-reason clamp1', title: item.license_note || '' }, item.reason || ''),
            el(
              'div',
              { class: 'row between mt' },
              el('button', { class: 'ghost sm', type: 'button', onclick: () => K.openExternal(item.url) }, 'Tonton'),
              el('button', { class: 'pri sm', type: 'button', onclick: () => queueUrls([item.url]) }, '1-Klik Klip'),
            ),
          ),
        );
      }),
    );
  } catch (err) {
    grid.replaceChildren(
      el('div', { class: 'empty-state' }, el('p', {}, err.message || 'Gagal memuat Viral Radar.')),
    );
  }
}

$('disc-add-niche')?.addEventListener('click', async () => {
  const label = ($('disc-new-label')?.value || '').trim();
  const query = ($('disc-new-query')?.value || '').trim();
  if (!label || !query) return toast('Isi nama niche dan kata kunci pencarian', true);
  try {
    const res = await api('/discovery/niches', {
      method: 'POST',
      body: { label, query },
    });
    currentNiche = res.niche.id;
    if ($('disc-new-label')) $('disc-new-label').value = '';
    if ($('disc-new-query')) $('disc-new-query').value = '';
    if ($('disc-q')) $('disc-q').value = '';
    nichesLoaded = false;
    await loadNiches();
    loadTrending(false);
    toast(`Niche "${label}" ditambahkan!`);
  } catch (err) {
    toast(err.message || 'Gagal menambah niche', true);
  }
});

$('disc-search-btn')?.addEventListener('click', () => loadTrending(false));
$('disc-refresh-btn')?.addEventListener('click', () => loadTrending(true));
$('disc-mindur')?.addEventListener('change', () => loadTrending(false));
$('disc-clippable')?.addEventListener('change', () => loadTrending(false));
$('disc-queue-selected')?.addEventListener('click', () => queueUrls(Array.from(selectedUrls)));
$('disc-q')?.addEventListener('keydown', (ev) => {
  if (ev.key === 'Enter') loadTrending(false);
});

hooks.loadDiscovery = loadDiscovery;


async function loadWatchlists() {
  const box = $('wl-list');
  if (!box) return;
  try {
    const data = await api('/watchlist');
    const items = data.channels || [];
    if (!items.length) {
      box.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada channel di watchlist.')));
      return;
    }
    box.replaceChildren(
      ...items.map((ch) =>
        el(
          'div',
          { class: 'dash-row' },
          el(
            'div',
            { class: 'grow min0' },
            el('div', { class: 'dash-row-title clamp1' }, ch.name),
            el('div', { class: 'dash-row-meta clamp1' }, `${ch.channel_url}${ch.last_checked_at ? ` · dicek ${ch.last_checked_at}` : ''}`),
          ),
          el(
            'button',
            {
              class: 'ghost sm',
              type: 'button',
              onclick: async () => {
                await api(`/watchlist/${ch.id}`, { method: 'DELETE' });
                toast('Channel dihapus dari watchlist');
                loadWatchlists();
              },
            },
            'Hapus',
          ),
        ),
      ),
    );
  } catch { /* abaikan */ }
}

$('wl-add-btn')?.addEventListener('click', async () => {
  const name = ($('wl-ch-name')?.value || '').trim();
  const channel_url = ($('wl-ch-url')?.value || '').trim();
  if (!name || !channel_url) return toast('Isi nama dan URL channel YouTube', true);
  try {
    await api('/watchlist', { method: 'POST', body: { name, channel_url } });
    if ($('wl-ch-name')) $('wl-ch-name').value = '';
    if ($('wl-ch-url')) $('wl-ch-url').value = '';
    toast('Channel ditambahkan ke watchlist');
    loadWatchlists();
  } catch (err) {
    toast(err.message || 'Gagal menambah channel', true);
  }
});

$('wl-check-btn')?.addEventListener('click', async () => {
  const btn = $('wl-check-btn');
  btn.disabled = true;
  btn.textContent = 'Mengecek…';
  try {
    const res = await api('/watchlist/check', { method: 'POST' });
    const count = (res.queued_urls || []).length;
    if (count > 0) {
      hooks.pollActive?.();
      toast(`${count} video baru masuk antrian!`);
    } else {
      toast(`Selesai mengecek ${res.checked || 0} channel (belum ada video baru).`);
    }
    loadWatchlists();
  } catch (err) {
    toast(err.message || 'Gagal mengecek watchlist', true);
  } finally {
    btn.disabled = false;
    btn.textContent = 'Cek Video Baru Sekarang';
  }
});

const _origLoadDisc = hooks.loadDiscovery;
hooks.loadDiscovery = async (refresh = false) => {
  await _origLoadDisc?.(refresh);
  loadWatchlists();
};
