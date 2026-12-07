import { $, K, api, el, hooks, media, toast } from './core.js';

let authPoll = null;
let activeClipId = null;
let activeWmAccountId = null;

function wmSummaryLabel(wm) {
  if (!wm || wm.mode === 'inherit') return null;
  if (wm.mode === 'off') return 'WM: Mati';
  if (wm.mode === 'text') return `WM: ${wm.text || 'Teks'}`;
  if (wm.mode === 'image') return 'WM: Logo';
  return null;
}

function syncWmModalUi() {
  const mode = $('yt-wm-mode')?.value || 'inherit';
  $('yt-wm-text-wrap')?.classList.toggle('hidden', mode !== 'text');
  $('yt-wm-img-wrap')?.classList.toggle('hidden', mode !== 'image');
  $('yt-wm-style-wrap')?.classList.toggle('hidden', mode !== 'text' && mode !== 'image');
  if ($('yt-wm-op-val') && $('yt-wm-op')) $('yt-wm-op-val').textContent = `${$('yt-wm-op').value}%`;
  if ($('yt-wm-size-val') && $('yt-wm-size')) $('yt-wm-size-val').textContent = `${$('yt-wm-size').value}% lebar video`;
}

async function openChannelWatermarkModal(acc) {
  activeWmAccountId = acc.id;
  if ($('yt-wm-channel-label')) {
    $('yt-wm-channel-label').textContent = `Channel: ${acc.channel_title || 'YouTube Channel'} (${acc.channel_id || acc.id})`;
  }
  let wm = acc.watermark || { mode: 'inherit', text: '', position: 'tr', opacity: 0.85, size: 0.18, has_image: false };
  try {
    const res = await api(`/youtube/accounts/${encodeURIComponent(acc.id)}/watermark`);
    if (res?.watermark) wm = res.watermark;
  } catch (_) {}

  $('yt-wm-mode').value = wm.mode || 'inherit';
  $('yt-wm-text').value = wm.text || '';
  $('yt-wm-pos').value = wm.position || 'tr';
  $('yt-wm-op').value = String(Math.round((wm.opacity ?? 0.85) * 100));
  $('yt-wm-size').value = String(Math.round((wm.size ?? 0.18) * 100));

  const prev = $('yt-wm-preview');
  if (prev) {
    if (wm.has_image) {
      prev.src = `${media(`/youtube/accounts/${encodeURIComponent(acc.id)}/watermark-image`)}&v=${Date.now()}`;
      prev.classList.remove('hidden');
    } else {
      prev.classList.add('hidden');
      prev.removeAttribute('src');
    }
  }
  syncWmModalUi();
  $('yt-wm-modal')?.classList.remove('hidden');
}

function renderAccountsList(accounts) {
  const list = $('yt-accounts-list');
  if (!list) return;
  if (!accounts || !accounts.length) {
    list.replaceChildren();
    return;
  }
  list.replaceChildren(
    ...accounts.map((acc) => {
      const wmLabel = wmSummaryLabel(acc.watermark);
      return el(
        'div',
        { class: 'dash-row' },
        el(
          'div',
          { class: 'grow min0' },
          el('div', { class: 'dash-row-title clamp1' }, acc.channel_title || 'YouTube Channel'),
          el('div', { class: 'dash-row-meta clamp1' }, wmLabel ? `${acc.channel_id || acc.id} · ${wmLabel}` : (acc.channel_id || acc.id)),
        ),
        el(
          'button',
          {
            class: 'ghost sm',
            type: 'button',
            onclick: () => openChannelWatermarkModal(acc),
          },
          'Watermark',
        ),
        acc.active
          ? el('span', { class: 'badge-pill ok' }, 'Aktif')
          : el(
              'button',
              {
                class: 'ghost sm',
                type: 'button',
                onclick: async () => {
                  await api(`/youtube/accounts/${encodeURIComponent(acc.id)}/activate`, { method: 'POST' });
                  toast(`Channel aktif diganti ke ${acc.channel_title}`);
                  loadYoutubeStatus();
                },
              },
              'Jadikan Aktif',
            ),
        el(
          'button',
          {
            class: 'ghost sm',
            type: 'button',
            onclick: async () => {
              await api(`/youtube/accounts/${encodeURIComponent(acc.id)}`, { method: 'DELETE' });
              toast(`Channel ${acc.channel_title} dihapus`);
              loadYoutubeStatus();
            },
          },
          'Hapus',
        ),
      );
    }),
  );
}

export async function loadYoutubeStatus() {
  const box = $('yt-oauth-status');
  try {
    const st = await api('/youtube/status');
    const connBtn = $('yt-oauth-connect');
    const discBtn = $('yt-oauth-disconnect');
    const accounts = (st.accounts && st.accounts.length)
      ? st.accounts
      : (st.connected
          ? [{
              id: st.active_account_id || st.channel_id || 'default',
              channel_id: st.channel_id || '',
              channel_title: st.channel_title || 'YouTube Channel',
              active: true,
            }]
          : []);
    renderAccountsList(accounts);

    const accSel = $('yt-up-account');
    if (accSel) {
      accSel.replaceChildren();
      if (!accounts.length) {
        accSel.append(el('option', { value: '' }, 'Belum ada channel terhubung'));
      } else {
        for (const a of accounts) {
          const opt = el('option', { value: a.id }, `${a.channel_title}${a.active ? ' (Aktif)' : ''}`);
          if (a.active) opt.selected = true;
          accSel.append(opt);
        }
      }
    }

    if (!box) return st;
    if (st.connected) {
      box.textContent = `${accounts.length} channel terhubung · Aktif: ${st.channel_title || st.channel_id || 'YouTube Channel'}`;
      box.className = 'hint ok';
      connBtn?.classList.remove('hidden');
      discBtn?.classList.remove('hidden');
    } else if (st.configured) {
      box.textContent = `OAuth siap (${st.client_id_masked}). Klik "+ Tambah Akun YouTube" untuk login Google.`;
      box.className = 'hint';
      connBtn?.classList.remove('hidden');
      discBtn?.classList.add('hidden');
    } else {
      box.textContent = 'Belum dikonfigurasi. Isi Google OAuth Client ID & Secret (Desktop App) di bawah.';
      box.className = 'hint';
      connBtn?.classList.add('hidden');
      discBtn?.classList.add('hidden');
    }
    if (st.auth_error) {
      box.textContent = `Error otorisasi: ${st.auth_error}`;
      box.className = 'hint bad';
    }
    return st;
  } catch {
    return null;
  }
}

$('yt-oauth-save')?.addEventListener('click', async () => {
  const client_id = ($('yt-client-id')?.value || '').trim();
  const client_secret = ($('yt-client-secret')?.value || '').trim();
  if (!client_id || !client_secret) return toast('Isi Client ID dan Client Secret', true);
  try {
    await api('/youtube/config', { method: 'POST', body: { client_id, client_secret } });
    if ($('yt-client-secret')) $('yt-client-secret').value = '';
    toast('Konfigurasi OAuth YouTube disimpan');
    loadYoutubeStatus();
  } catch (err) {
    toast(err.message || 'Gagal menyimpan konfigurasi', true);
  }
});

$('yt-oauth-connect')?.addEventListener('click', async () => {
  try {
    const before = await api('/youtube/status').catch(() => ({ accounts: [] }));
    const prevCount = (before.accounts || []).length;
    const res = await api('/youtube/auth/start', { method: 'POST' });
    K.openExternal(res.auth_url);
    toast('Selesaikan login Google di browser…');
    clearInterval(authPoll);
    let ticks = 0;
    authPoll = setInterval(async () => {
      ticks += 1;
      const st = await loadYoutubeStatus();
      const nowCount = (st?.accounts || []).length;
      if (nowCount > prevCount || st?.auth_error || ticks > 60) {
        clearInterval(authPoll);
      }
    }, 2000);
  } catch (err) {
    toast(err.message || 'Gagal memulai login YouTube', true);
  }
});

$('yt-oauth-disconnect')?.addEventListener('click', async () => {
  try {
    await api('/youtube/disconnect', { method: 'POST' });
    toast('Semua akun YouTube diputuskan');
    loadYoutubeStatus();
  } catch (err) {
    toast(err.message || 'Gagal memutuskan akun', true);
  }
});

export function openYoutubeModal(clip) {
  activeClipId = clip.id;
  const modal = $('yt-upload-modal');
  if (!modal) return;
  loadYoutubeStatus();
  let title = clip.hook_title || 'AryoClip Video';
  if (['face916', 'gaming916', 'blurbg916'].includes(clip.format) && !/#shorts/i.test(title)) {
    title = `${title.slice(0, 90)} #Shorts`;
  }
  $('yt-up-title').value = title;
  $('yt-up-desc').value = clip.social_caption || '';
  $('yt-up-tags').value = 'AryoClip, Shorts';
  $('yt-up-privacy').value = 'private';
  $('yt-up-publish-at').value = '';
  if ($('yt-up-with-thumb')) $('yt-up-with-thumb').checked = true;
  const img = $('yt-up-thumb-img');
  if (img) {
    if (clip.thumb_path) {
      img.src = `${media(`/clips/${clip.id}/thumb`)}&v=${Date.now()}`;
      img.classList.remove('hidden');
    } else {
      img.classList.add('hidden');
      img.removeAttribute('src');
    }
  }
  $('yt-up-result').classList.add('hidden');
  $('yt-up-result').textContent = '';
  $('yt-up-submit').disabled = false;
  $('yt-up-submit').textContent = 'Upload ke YouTube';
  modal.classList.remove('hidden');
}

$('yt-up-close')?.addEventListener('click', () => $('yt-upload-modal')?.classList.add('hidden'));

$('yt-up-open-studio')?.addEventListener('click', () => {
  if (!activeClipId) return;
  $('yt-upload-modal')?.classList.add('hidden');
  hooks.openThumbnailStudio?.(activeClipId);
});

$('yt-up-gen-thumb')?.addEventListener('click', async () => {
  if (!activeClipId) return;
  const btn = $('yt-up-gen-thumb');
  btn.disabled = true;
  btn.textContent = 'Membuat…';
  try {
    await api(`/clips/${activeClipId}/thumbnail`, {
      method: 'POST',
      body: {
        text: $('yt-up-title')?.value || '',
        with_text: true,
        aspect: 'auto',
      },
    });
    const img = $('yt-up-thumb-img');
    if (img) {
      img.src = `${media(`/clips/${activeClipId}/thumb`)}&v=${Date.now()}`;
      img.classList.remove('hidden');
    }
    toast('Thumbnail berhasil dibuat!');
  } catch (err) {
    toast(err.message || 'Gagal membuat thumbnail', true);
  } finally {
    btn.disabled = false;
    btn.textContent = 'Generate Thumbnail';
  }
});

$('yt-up-submit')?.addEventListener('click', async () => {
  if (!activeClipId) return;
  const btn = $('yt-up-submit');
  const resBox = $('yt-up-result');
  btn.disabled = true;
  btn.textContent = 'Mengupload…';
  resBox.classList.add('hidden');

  const rawPublish = ($('yt-up-publish-at')?.value || '').trim();
  const publish_at = rawPublish ? new Date(rawPublish).toISOString() : null;
  const tags = ($('yt-up-tags')?.value || '').split(',').map((s) => s.trim()).filter(Boolean);

  try {
    const res = await api('/youtube/upload', {
      method: 'POST',
      body: {
        clip_id: activeClipId,
        account_id: $('yt-up-account')?.value || null,
        title: $('yt-up-title').value,
        description: $('yt-up-desc').value,
        tags,
        privacy_status: $('yt-up-privacy').value,
        publish_at,
        upload_thumbnail: Boolean($('yt-up-with-thumb')?.checked),
      },
    });
    toast('Video berhasil diupload ke YouTube!');
    if (!res.thumbnail_set && res.thumbnail_error) {
      toast(`Thumbnail gagal dipasang: ${res.thumbnail_error}`, true);
    }
    const thumbNote = res.thumbnail_set
      ? ' (Thumbnail terpasang)'
      : res.thumbnail_error
        ? ` (Thumbnail gagal: ${res.thumbnail_error})`
        : '';
    const wmNote = res.watermark_applied ? ' (Watermark channel dipasang)' : '';
    resBox.textContent = `Berhasil!${wmNote}${thumbNote} Link: ${res.url}`;
    resBox.classList.remove('hidden');
    resBox.onclick = () => K.openExternal(res.url);
    btn.textContent = 'Selesai';
  } catch (err) {
    toast(err.message || 'Upload gagal', true);
    btn.disabled = false;
    btn.textContent = 'Upload ke YouTube';
  }
});

$('yt-wm-close')?.addEventListener('click', () => $('yt-wm-modal')?.classList.add('hidden'));
['yt-wm-mode', 'yt-wm-op', 'yt-wm-size'].forEach((id) => $(id)?.addEventListener('input', syncWmModalUi));
$('yt-wm-pick')?.addEventListener('click', async () => {
  if (!activeWmAccountId) return;
  const p = await K.pickImage?.();
  if (!p) return;
  try {
    await api(`/youtube/accounts/${encodeURIComponent(activeWmAccountId)}/watermark-image`, {
      method: 'PUT',
      body: { path: p },
    });
    const prev = $('yt-wm-preview');
    if (prev) {
      prev.src = `${media(`/youtube/accounts/${encodeURIComponent(activeWmAccountId)}/watermark-image`)}&v=${Date.now()}`;
      prev.classList.remove('hidden');
    }
    toast('Logo watermark channel disimpan.');
  } catch (err) {
    toast(err.message || 'Gagal menyimpan logo channel', true);
  }
});
$('yt-wm-save')?.addEventListener('click', async () => {
  if (!activeWmAccountId) return;
  const mode = $('yt-wm-mode')?.value || 'inherit';
  if (mode === 'text' && !$('yt-wm-text')?.value.trim()) {
    toast('Isi teks watermark channel dulu.', true);
    return;
  }
  if (mode === 'image' && $('yt-wm-preview')?.classList.contains('hidden')) {
    toast('Pilih gambar logo channel dulu.', true);
    return;
  }
  try {
    await api(`/youtube/accounts/${encodeURIComponent(activeWmAccountId)}/watermark`, {
      method: 'PUT',
      body: {
        mode,
        text: $('yt-wm-text')?.value.trim() || '',
        position: $('yt-wm-pos')?.value || 'tr',
        opacity: Number($('yt-wm-op')?.value || 85) / 100,
        size: Number($('yt-wm-size')?.value || 18) / 100,
      },
    });
    toast('Watermark channel disimpan!');
    $('yt-wm-modal')?.classList.add('hidden');
    loadYoutubeStatus();
  } catch (err) {
    toast(err.message || 'Gagal menyimpan watermark channel', true);
  }
});

hooks.loadYoutubeStatus = loadYoutubeStatus;
hooks.openYoutubeModal = openYoutubeModal;
