import { $, K, api, hooks, isWeb, media, toast } from './core.js';

let pickedFile = null;
let stylesLoaded = false;

async function ensureNarrateReady() {
  if (stylesLoaded) return;
  const sel = $('nar-style');
  if (!sel) return;
  try {
    const list = await api('/caption-styles');
    sel.replaceChildren();
    for (const s of list || []) {
      const opt = document.createElement('option');
      opt.value = s.id;
      opt.textContent = s.name;
      if (s.id === 'builtin-karaoke-emas') opt.selected = true;
      sel.append(opt);
    }
    stylesLoaded = true;
  } catch { /* abaikan */ }
}

async function resolveVideoPath() {
  if (!pickedFile) throw new Error('Pilih file video rekaman hening terlebih dahulu');
  if (!isWeb) return pickedFile;
  const fd = new FormData();
  fd.append('file', pickedFile);
  const res = await fetch('/api/web-upload/video', { method: 'POST', body: fd });
  if (!res.ok) throw new Error('Gagal mengunggah video ke server lokal');
  const data = await res.json();
  return data.path;
}

$('nar-pick')?.addEventListener('click', async () => {
  const f = await K.pickVideo();
  if (!f) return;
  pickedFile = f;
  const name = typeof f === 'string' ? f.split(/[/\\]/).pop() : f.name;
  $('nar-file-name').textContent = name || 'Video dipilih';
});

$('nar-gen-script')?.addEventListener('click', async () => {
  const btn = $('nar-gen-script');
  btn.disabled = true;
  btn.textContent = 'Menganalisis layar…';
  try {
    const file_path = await resolveVideoPath();
    pickedFile = file_path;
    const res = await api('/narrate/script', {
      method: 'POST',
      body: JSON.stringify({
        file_path,
        topic: $('nar-topic')?.value || '',
        language: $('nar-lang')?.value || 'id',
      }),
    });
    $('nar-script').value = res.script || '';
    toast(`Naskah dibuat dari ${res.frames_used || 0} frame video (${res.duration_s}s).`);
  } catch (err) {
    toast(err.message || 'Gagal membuat naskah', true);
  } finally {
    btn.disabled = false;
    btn.textContent = '1. Buat Naskah AI dari Video';
  }
});

$('nar-render-btn')?.addEventListener('click', async () => {
  const script = ($('nar-script')?.value || '').trim();
  if (!script) return toast('Isi atau buat naskah narasi terlebih dahulu', true);
  const btn = $('nar-render-btn');
  btn.disabled = true;
  btn.textContent = 'Membuat suara & render…';
  try {
    const file_path = await resolveVideoPath();
    pickedFile = file_path;
    const res = await api('/narrate/render', {
      method: 'POST',
      body: JSON.stringify({
        file_path,
        script,
        language: $('nar-lang')?.value || 'id',
        aspect: $('nar-aspect')?.value || '9:16',
        style_id: $('nar-style')?.value || null,
      }),
    });
    const vid = $('nar-preview');
    const outBox = $('nar-result');
    if (vid) vid.src = media(res.video_url);
    if ($('nar-dl-mp4')) $('nar-dl-mp4').href = media(res.video_url);
    if ($('nar-dl-srt')) $('nar-dl-srt').href = media(res.srt_url);
    outBox?.classList.remove('hidden');
    toast(`Video narasi + ${res.words_count} kata subtitle selesai dibuat!`);
  } catch (err) {
    toast(err.message || 'Gagal merender video narasi', true);
  } finally {
    btn.disabled = false;
    btn.textContent = '2. Generate Suara & Render Video';
  }
});

hooks.loadNarrate = ensureNarrateReady;
