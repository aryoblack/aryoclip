import { $, FORMAT_SIZES, K, S, api, choice, el, hooks, isWeb, toast, uploadFile } from './core.js';

export function setFile(p) {
  S.filePath = p;
  const name = p ? (isWeb ? p.name : p.split(/[\\/]/).pop()) : '';
  $('drop').classList.toggle('has-file', !!p);
  $('file-chip').classList.toggle('hidden', !p);
  $('source-alt').classList.toggle('hidden', !!p);
  $('file-name').textContent = name;
  $('file-name').title = isWeb ? name : p || '';
  if (p) $('url').value = '';
  updateRunButton();
}

export function updateRunButton() {
  const isBatch = $('batch-mode').checked;
  const hasSource = isBatch
    ? $('batch-urls').value.split('\n').some((x) => x.trim())
    : !!($('url').value.trim() || S.filePath);
  $('run').disabled = S.submitting || !hasSource || !S.ready.ok;
  $('run').title = !hasSource ? 'Tempel link atau pilih file dulu' : !S.ready.ok ? 'Lengkapi pengaturan dulu' : '';
}

function updateResolutionLabels(format) {
  const sizes = FORMAT_SIZES[format] || FORMAT_SIZES.vertical;
  Array.from($('res').options).forEach((option, i) => {
    const label = { '2k': '2K', '4k': '4K' }[option.value] || option.value;
    option.textContent = `${label} · ${sizes[i].join('×')}`;
  });
}

const fmtChoice = choice('format', (v) => {
  $('split-box').classList.toggle('hidden', v !== 'gaming916');
  updateResolutionLabels(v);
});
updateResolutionLabels(fmtChoice.get());

const durChoice = choice('duration', updateMoreSummary);
export function updateMoreSummary() {
  const d = durChoice.get() || '30-60';
  const label = d.includes('-') ? `${d.replace('-', '–')} dtk` : `${d} dtk`;
  const compile = $('compile-mode').checked;
  $('count').disabled = compile;
  $('compile-hint').textContent = compile
    ? 'Semua potongan yang cocok di seluruh video akan dijahit jadi 1 klip.'
    : 'Kosongkan untuk cari momen viral otomatis seperti biasa.';
  const n = Math.max(1, Math.min(10, parseInt($('count').value, 10) || 5));
  const lang = $('lang').value;
  const langTxt = lang === 'id' ? ' · Indonesia' : lang === 'en' ? ' · Inggris' : '';
  $('more-sum').textContent = `Durasi ${label} · ${compile ? '1 klip kompilasi' : `${n} klip`} · ${$('res').selectedOptions[0].textContent}${langTxt}`;
}

export async function refreshRunNote() {
  try {
    const st = await api('/settings');
    S.settingsCache = st;
    const p = st.settings.provider;
    const offline = st.settings.transcribe_mode === 'offline';
    const missing = [];
    if (!offline && !st.keys.groq) missing.push('API key Groq untuk transkrip online (atau ubah Transkrip ke Offline)');
    if (offline && !st.settings.whisper[st.settings.whisper_model].installed) missing.push('model transkrip offline');
    if (!st.keys[p] && !st.providers[p].key_optional && !(p === 'groq' && missing.length)) missing.push(`API key ${st.providers[p].label}`);
    S.ready = { ok: !missing.length, missing };
    const box = $('ready');
    box.innerHTML = '';
    if (missing.length) {
      box.append(el('span', { class: 'warn' }, `Belum siap: ${missing.join(', ')}.`),
        el('button', { class: 'ghost sm', onclick: () => hooks.show('settings') }, 'Buka Pengaturan'));
    } else {
      box.append(el('span', {}, `AI ${st.providers[p].label} · transkrip ${offline ? 'offline' : 'online'} · hasil ke ${st.settings.output_dir_effective}`));
    }
  } catch { /* backend belum siap */ }
  updateRunButton();
}

$('pick').onclick = async () => { const p = await K.pickVideo(); if (p) setFile(p); };
$('clear-file').onclick = () => { setFile(null); $('url').focus(); };
$('url').addEventListener('input', () => { if ($('url').value.trim()) setFile(null); updateRunButton(); });
$('batch-mode').onchange = () => {
  const on = $('batch-mode').checked;
  $('url').classList.toggle('hidden', on);
  $('source-alt').classList.toggle('hidden', on);
  $('batch-urls').classList.toggle('hidden', !on);
  if (on) setFile(null);
  updateRunButton();
};
$('batch-urls').oninput = updateRunButton;

const drop = $('drop');
['dragenter', 'dragover'].forEach((e) => drop.addEventListener(e, (ev) => { ev.preventDefault(); drop.classList.add('over'); }));
['dragleave', 'drop'].forEach((e) => drop.addEventListener(e, () => drop.classList.remove('over')));
drop.addEventListener('drop', (ev) => {
  ev.preventDefault();
  const f = ev.dataTransfer.files[0];
  if (!f) return;
  if (!/\.(mp4|mov|mkv|webm|m4v|avi)$/i.test(f.name)) return toast('Format file belum didukung. Pakai MP4, MOV, MKV, atau WEBM.', true);
  setFile(K.pathForFile(f));
});
['dragover', 'drop'].forEach((e) => window.addEventListener(e, (ev) => ev.preventDefault()));

$('split').addEventListener('input', () => { $('split-val').textContent = `${$('split').value}%`; });
$('subs').addEventListener('change', () => {
  $('create-presets').classList.toggle('dim', !$('subs').checked);
  $('sub-lang-box').classList.toggle('dim', !$('subs').checked);
});
['count', 'res', 'lang'].forEach((id) => $(id).addEventListener('input', updateMoreSummary));
$('compile-mode').addEventListener('change', updateMoreSummary);

$('run').onclick = async () => {
  if (S.submitting) return;
  const isBatch = $('batch-mode').checked;
  const url = $('url').value.trim();
  const batchUrls = isBatch ? $('batch-urls').value.split('\n').map((x) => x.trim()).filter(Boolean) : [];
  if (isBatch && !batchUrls.length) return toast('Tempel minimal 1 link di mode batch.', true);
  if (!isBatch && !url && !S.filePath) return toast('Tempel link video atau pilih file dulu.', true);
  S.submitting = true;
  $('run').disabled = true;
  try {
    const compile = $('compile-mode').checked;
    const baseOpts = {
      clip_count: compile ? 1 : Math.max(1, Math.min(10, parseInt($('count').value, 10) || 5)),
      clip_duration: durChoice.get(),
      format: fmtChoice.get(),
      resolution: $('res').value,
      language: $('lang').value || null,
      subtitle_on: $('subs').checked,
      subtitle_lang: $('sub-lang').value || null,
      gaming_split: Number($('split').value) / 100,
      caption_style_id: S.createStyleId,
      title_overlay: $('title-ov').checked,
      hook_clip_on: $('hook-clip').checked,
      prompt: $('prompt').value.trim() || null,
      compile_mode: compile,
    };
    let s;
    if (isBatch) {
      const res = await api('/sessions/batch', { method: 'POST', body: { ...baseOpts, urls: batchUrls } });
      s = res.sessions[0];
      $('batch-urls').value = '';
      toast(`${res.count} video masuk antrean.`);
    } else {
      const options = { ...baseOpts, url: url || null, file_path: url || isWeb ? null : S.filePath };
      if (isWeb && !url) toast('Mengunggah video…');
      s = isWeb && !url
        ? await uploadFile('video', S.filePath, options)
        : await api('/sessions', { method: 'POST', body: options });
      $('url').value = '';
    }
    $('prompt').value = '';
    $('compile-mode').checked = false;
    updateMoreSummary();
    setFile(null);
    hooks.openSession(s.id);
    hooks.pollActive();
  } catch (e) {
    toast(e.message, true);
  } finally {
    S.submitting = false;
    updateRunButton();
  }
};

hooks.refreshRunNote = refreshRunNote;
