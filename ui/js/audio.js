import { $, K, api, isWeb, media, toast, uploadFile } from './core.js';

let pickedVideo = null;
let lastOutputPath = null;
let sttAudioSource = null;
let lastSttTimestampText = '';

async function resolveVideoPath() {
  if (!pickedVideo) throw new Error('Pilih file video terlebih dahulu');
  if (!isWeb || typeof pickedVideo === 'string') return pickedVideo;
  const fd = new FormData();
  fd.append('file', pickedVideo);
  const res = await fetch('/api/web-upload/video', { method: 'POST', body: fd });
  if (!res.ok) throw new Error('Gagal mengunggah video ke server lokal');
  const data = await res.json();
  return data.path;
}

async function resolveAudioPath() {
  if (!sttAudioSource) throw new Error('Extract audio dulu atau pilih file audio terlebih dahulu');
  if (!isWeb || typeof sttAudioSource === 'string') return sttAudioSource;
  const uploaded = await uploadFile('audio', sttAudioSource);
  return uploaded.path;
}

async function copyText(text, successMsg) {
  const val = (text || '').trim();
  if (!val) return toast('Belum ada teks untuk disalin', true);
  try {
    await navigator.clipboard.writeText(val);
    toast(successMsg);
  } catch {
    const ta = document.createElement('textarea');
    ta.value = val;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    try {
      document.execCommand('copy');
      toast(successMsg);
    } catch {
      toast('Gagal menyalin ke clipboard', true);
    } finally {
      ta.remove();
    }
  }
}

$('aud-pick')?.addEventListener('click', async () => {
  const f = await K.pickVideo();
  if (!f) return;
  pickedVideo = f;
  const name = typeof f === 'string' ? f.split(/[/\\]/).pop() : f.name;
  if ($('aud-file-name')) $('aud-file-name').textContent = name || 'Video dipilih';
});

$('aud-extract-btn')?.addEventListener('click', async () => {
  const btn = $('aud-extract-btn');
  const rawUrl = ($('aud-url')?.value || '').trim();
  if (!rawUrl && !pickedVideo) {
    return toast('Masukkan link YouTube atau pilih file video terlebih dahulu', true);
  }
  btn.disabled = true;
  btn.textContent = rawUrl ? 'Mengunduh & mengekstrak…' : 'Mengekstrak suara…';
  try {
    let file_path = null;
    if (!rawUrl) {
      file_path = await resolveVideoPath();
      pickedVideo = file_path;
    }
    const fmt = $('aud-fmt')?.value || 'mp3';
    const res = await api('/audio/extract', {
      method: 'POST',
      body: {
        file_path,
        url: rawUrl || null,
        fmt,
        bitrate: '192k',
        denoise: Boolean($('aud-denoise')?.checked),
      },
    });
    lastOutputPath = res.output_path;
    sttAudioSource = res.output_path;
    if ($('aud-stt-file-name')) {
      $('aud-stt-file-name').textContent = `Audio siap: ${res.filename}`;
    }
    const url = media(res.download_url);
    if ($('aud-preview')) $('aud-preview').src = url;
    if ($('aud-download')) {
      $('aud-download').href = url;
      $('aud-download').download = res.filename || `audio.${fmt}`;
    }
    const kb = Math.max(1, Math.round((res.size_bytes || 0) / 1024));
    if ($('aud-meta')) $('aud-meta').textContent = `${res.filename} · ${kb} KB`;
    $('aud-result')?.classList.remove('hidden');
    toast('Suara berhasil diekstrak!');
  } catch (err) {
    toast(err.message || 'Gagal mengekstrak suara', true);
  } finally {
    btn.disabled = false;
    btn.textContent = 'Extract Suara Sekarang';
  }
});

$('aud-show-file')?.addEventListener('click', () => {
  if (lastOutputPath) K.showItem(lastOutputPath);
});

$('aud-stt-pick')?.addEventListener('click', async () => {
  const f = await K.pickAudio();
  if (!f) return;
  sttAudioSource = f;
  const name = typeof f === 'string' ? f.split(/[/\\]/).pop() : f.name;
  if ($('aud-stt-file-name')) $('aud-stt-file-name').textContent = name || 'Audio dipilih';
});

async function runAudioToText() {
  const btn = $('aud-stt-btn');
  if (!sttAudioSource) {
    return toast('Extract suara dulu atau pilih file audio terlebih dahulu', true);
  }
  btn.disabled = true;
  btn.textContent = 'Mentranskrip audio…';
  try {
    const file_path = await resolveAudioPath();
    sttAudioSource = file_path;
    const language = $('aud-stt-lang')?.value || 'auto';
    const mode = $('aud-stt-mode')?.value || 'auto';
    const res = await api('/audio/transcribe', {
      method: 'POST',
      body: {
        file_path,
        language: language === 'auto' ? null : language,
        mode,
      },
    });
    const text = res.text || '';
    lastSttTimestampText = res.text_with_timestamps || text;
    if ($('aud-stt-text')) $('aud-stt-text').value = text;
    const wordsCount = text.trim() ? text.trim().split(/\s+/).length : 0;
    const langLabel = res.language ? ` · bahasa: ${res.language}` : '';
    const engLabel = res.engine ? `${res.engine}` : 'transkrip';
    if ($('aud-stt-meta')) {
      $('aud-stt-meta').textContent = `${engLabel}${langLabel} · ${wordsCount} kata`;
    }
    $('aud-stt-result')?.classList.remove('hidden');
    toast('Audio berhasil diubah menjadi teks!');
  } catch (err) {
    toast(err.message || 'Gagal mengubah audio menjadi teks', true);
  } finally {
    btn.disabled = false;
    btn.textContent = 'Ubah ke Teks';
  }
}

$('aud-stt-btn')?.addEventListener('click', runAudioToText);

$('aud-to-text-btn')?.addEventListener('click', () => {
  if (!lastOutputPath) return toast('Extract suara terlebih dahulu', true);
  sttAudioSource = lastOutputPath;
  $('aud-stt-card')?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  runAudioToText();
});

$('aud-stt-copy')?.addEventListener('click', () => {
  copyText($('aud-stt-text')?.value, 'Teks berhasil disalin ke clipboard!');
});

$('aud-stt-copy-ts')?.addEventListener('click', () => {
  copyText(lastSttTimestampText || $('aud-stt-text')?.value, 'Teks + timestamp berhasil disalin!');
});
