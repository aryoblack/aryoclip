import { $, K, api, hooks, media, toast } from './core.js';

let authPoll = null;
let activeClipId = null;

export async function loadYoutubeStatus() {
  const box = $('yt-oauth-status');
  if (!box) return;
  try {
    const st = await api('/youtube/status');
    const connBtn = $('yt-oauth-connect');
    const discBtn = $('yt-oauth-disconnect');
    if (st.connected) {
      box.textContent = `Terhubung ke channel: ${st.channel_title || st.channel_id || 'YouTube Channel'}`;
      box.className = 'hint ok';
      connBtn?.classList.add('hidden');
      discBtn?.classList.remove('hidden');
      clearInterval(authPoll);
    } else if (st.configured) {
      box.textContent = `OAuth siap (${st.client_id_masked}). Klik "Hubungkan YouTube" untuk login Google.`;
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
  } catch { /* abaikan */ }
}

$('yt-oauth-save')?.addEventListener('click', async () => {
  const client_id = ($('yt-client-id')?.value || '').trim();
  const client_secret = ($('yt-client-secret')?.value || '').trim();
  if (!client_id || !client_secret) return toast('Isi Client ID dan Client Secret', true);
  try {
    await api('/youtube/config', { method: 'POST', body: JSON.stringify({ client_id, client_secret }) });
    if ($('yt-client-secret')) $('yt-client-secret').value = '';
    toast('Konfigurasi OAuth YouTube disimpan');
    loadYoutubeStatus();
  } catch (err) {
    toast(err.message || 'Gagal menyimpan konfigurasi', true);
  }
});

$('yt-oauth-connect')?.addEventListener('click', async () => {
  try {
    const res = await api('/youtube/auth/start', { method: 'POST' });
    K.openExternal(res.auth_url);
    toast('Selesaikan login Google di browser…');
    clearInterval(authPoll);
    let ticks = 0;
    authPoll = setInterval(async () => {
      ticks += 1;
      await loadYoutubeStatus();
      if (ticks > 60) clearInterval(authPoll);
    }, 2000);
  } catch (err) {
    toast(err.message || 'Gagal memulai login YouTube', true);
  }
});

$('yt-oauth-disconnect')?.addEventListener('click', async () => {
  try {
    await api('/youtube/disconnect', { method: 'POST' });
    toast('Akun YouTube diputuskan');
    loadYoutubeStatus();
  } catch (err) {
    toast(err.message || 'Gagal memutuskan akun', true);
  }
});

export function openYoutubeModal(clip) {
  activeClipId = clip.id;
  const modal = $('yt-upload-modal');
  if (!modal) return;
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

$('yt-up-gen-thumb')?.addEventListener('click', async () => {
  if (!activeClipId) return;
  const btn = $('yt-up-gen-thumb');
  btn.disabled = true;
  btn.textContent = 'Membuat…';
  try {
    await api(`/clips/${activeClipId}/thumbnail`, {
      method: 'POST',
      body: JSON.stringify({
        text: $('yt-up-title')?.value || '',
        with_text: true,
        aspect: '16:9',
      }),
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
      body: JSON.stringify({
        clip_id: activeClipId,
        title: $('yt-up-title').value,
        description: $('yt-up-desc').value,
        tags,
        privacy_status: $('yt-up-privacy').value,
        publish_at,
        upload_thumbnail: Boolean($('yt-up-with-thumb')?.checked),
      }),
    });
    toast('Video berhasil diupload ke YouTube!');
    const thumbNote = res.thumbnail_set ? ' (Thumbnail terpasang)' : '';
    resBox.textContent = `Berhasil!${thumbNote} Link: ${res.url}`;
    resBox.classList.remove('hidden');
    resBox.onclick = () => K.openExternal(res.url);
    btn.textContent = 'Selesai';
  } catch (err) {
    toast(err.message || 'Upload gagal', true);
    btn.disabled = false;
    btn.textContent = 'Upload ke YouTube';
  }
});

hooks.loadYoutubeStatus = loadYoutubeStatus;
hooks.openYoutubeModal = openYoutubeModal;
