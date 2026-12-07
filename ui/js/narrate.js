import { $, K, api, hooks, isWeb, media, toast } from './core.js';

let pickedFile = null;
let pickedAudio = null;
let stylesLoaded = false;
let voicesLoaded = false;

async function ensureNarrateReady() {
  if (!stylesLoaded) {
    const sel = $('nar-style');
    if (sel) {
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
  }
  const vsel = $('nar-voice');
  if (vsel) {
    const prevVoice = vsel.value;
    try {
      const res = await api('/narrate/voices');
      vsel.replaceChildren();
      for (const v of res.voices || []) {
        const opt = document.createElement('option');
        opt.value = v.id;
        opt.textContent = v.label;
        if (prevVoice && v.id === prevVoice) opt.selected = true;
        vsel.append(opt);
      }
      voicesLoaded = true;
    } catch { /* abaikan */ }
  }
}

$('nar-open-vs')?.addEventListener('click', () => hooks.show?.('voice-studio'));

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

async function resolveAudioPath() {
  if (!pickedAudio) return null;
  if (!isWeb || typeof pickedAudio === 'string') return pickedAudio;
  const fd = new FormData();
  fd.append('file', pickedAudio);
  const res = await fetch('/api/web-upload/audio', { method: 'POST', body: fd });
  if (!res.ok) throw new Error('Gagal mengunggah file suara ke server lokal');
  const data = await res.json();
  return data.path;
}

$('nar-pick-audio')?.addEventListener('click', async () => {
  const f = await K.pickAudio();
  if (!f) return;
  pickedAudio = f;
  const name = typeof f === 'string' ? f.split(/[/\\]/).pop() : f.name;
  if ($('nar-audio-name')) $('nar-audio-name').textContent = `Suara sendiri: ${name}`;
  $('nar-clear-audio')?.classList.remove('hidden');
});

$('nar-clear-audio')?.addEventListener('click', () => {
  pickedAudio = null;
  if ($('nar-audio-name')) $('nar-audio-name').textContent = 'Pakai suara AI di atas';
  $('nar-clear-audio')?.classList.add('hidden');
});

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
      body: {
        file_path,
        topic: $('nar-topic')?.value || '',
        language: $('nar-lang')?.value || 'id',
        narration_style: $('nar-preset')?.value || 'Casual',
      },
    });
    $('nar-script').value = res.script || '';
    const msg = res.vision_used
      ? `Naskah dibuat akurat oleh AI Vision (${res.frames_used || 0} frame · ${res.duration_s}s).`
      : (res.note || `Naskah dibuat (${res.duration_s}s).`);
    toast(msg, !res.vision_used && !($('nar-topic')?.value || '').trim());
  } catch (err) {
    toast(err.message || 'Gagal membuat naskah', true);
  } finally {
    btn.disabled = false;
    btn.textContent = '1. Buat Naskah AI dari Video';
  }
});

$('nar-sample-btn')?.addEventListener('click', async () => {
  const btn = $('nar-sample-btn');
  btn.disabled = true;
  btn.textContent = 'Memuat suara…';
  try {
    const res = await api('/narrate/sample', {
      method: 'POST',
      body: {
        text: ($('nar-script')?.value || '').trim(),
        language: $('nar-lang')?.value || 'id',
        voice: $('nar-voice')?.value || null,
      },
    });
    const au = $('nar-sample-audio');
    if (au) {
      au.src = media(res.audio_url);
      au.classList.remove('hidden');
      au.play().catch(() => {});
    }
  } catch (err) {
    toast(err.message || 'Gagal membuat sample suara', true);
  } finally {
    btn.disabled = false;
    btn.textContent = 'Dengar Sample';
  }
});

$('nar-render-btn')?.addEventListener('click', async () => {
  const script = ($('nar-script')?.value || '').trim();
  if (!pickedAudio && !script) return toast('Isi naskah narasi atau upload suara sendiri terlebih dahulu', true);
  const btn = $('nar-render-btn');
  btn.disabled = true;
  btn.textContent = 'Membuat suara & render…';
  try {
    const file_path = await resolveVideoPath();
    pickedFile = file_path;
    const audio_path = await resolveAudioPath();
    if (audio_path) pickedAudio = audio_path;
    const res = await api('/narrate/render', {
      method: 'POST',
      body: {
        file_path,
        script,
        audio_path,
        language: $('nar-lang')?.value || 'id',
        voice: $('nar-voice')?.value || null,
        aspect: $('nar-aspect')?.value || '9:16',
        style_id: $('nar-style')?.value || null,
      },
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
