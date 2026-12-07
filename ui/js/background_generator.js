// AI Quote Background Generator Frontend Controller
import { $, K, el, hooks, toast } from './core.js';

const bgApi = () => window.aryoclip?.backgroundGenerator;
const qApi = () => window.aryoclip?.quote;

const BG = {
  tab: 'generator',
  currentAsset: null,
  currentBundle: null,
  presets: [],
  pollTimer: null,
  blobUrl: null,
};

function switchBgTab(tab) {
  BG.tab = tab;
  document.querySelectorAll('#bg-tabs .qv-tab').forEach((b) => {
    const on = b.dataset.bgTab === tab;
    b.classList.toggle('on', on);
    b.classList.toggle('pri', on);
    b.classList.toggle('ghost', !on);
  });
  document.querySelectorAll('.bg-panel').forEach((p) => {
    p.classList.toggle('hidden', p.dataset.bgPanel !== tab);
  });
  if (tab === 'library') refreshLibrary();
  if (tab === 'history') refreshHistory();
  if (tab === 'providers') refreshProvidersAndPresets();
}

async function setPreviewVideo(localPath, metaText) {
  const vid = $('bg-preview-video');
  const empty = $('bg-preview-empty');
  if (!vid) return;
  if (!localPath) {
    vid.classList.add('hidden');
    empty?.classList.remove('hidden');
    return;
  }
  try {
    if (qApi()?.readMediaBytes) {
      const buf = await qApi().readMediaBytes(localPath);
      const bytes = buf instanceof ArrayBuffer ? new Uint8Array(buf) : new Uint8Array(buf);
      if (BG.blobUrl) URL.revokeObjectURL(BG.blobUrl);
      BG.blobUrl = URL.createObjectURL(new Blob([bytes], { type: 'video/mp4' }));
      vid.src = BG.blobUrl;
    } else {
      vid.src = `file:///${localPath.replace(/\\/g, '/')}`;
    }
    vid.classList.remove('hidden');
    empty?.classList.add('hidden');
    if ($('bg-prev-meta') && metaText) $('bg-prev-meta').textContent = metaText;
    vid.play().catch(() => {});
  } catch (e) {
    toast(`Gagal memuat preview video: ${e}`, true);
  }
}

export async function loadBackgroundGenerator(prefill) {
  const api = bgApi();
  if (!api) {
    if ($('bg-progress-pill')) $('bg-progress-pill').textContent = 'Butuh Tauri Desktop Runtime';
    return;
  }
  if (prefill) {
    if (prefill.quote_text && $('bg-quote-text')) $('bg-quote-text').value = prefill.quote_text;
    if (prefill.ratio && $('bg-ratio')) $('bg-ratio').value = prefill.ratio;
    if (prefill.quote_project_id && $('bg-quote-proj-target')) {
      $('bg-quote-proj-target').dataset.pendingValue = prefill.quote_project_id;
    }
  }
  await Promise.all([refreshPresets(), refreshQuoteProjectsTarget(), refreshLibrary(), refreshHistory()]);
}

async function refreshQuoteProjectsTarget() {
  const sel = $('bg-quote-proj-target');
  if (!sel || !qApi()) return;
  try {
    const projs = await qApi().listProjects(30);
    const pending = sel.dataset.pendingValue || sel.value;
    sel.replaceChildren(el('option', { value: '' }, '— Simpan ke Library saja —'));
    for (const p of projs || []) {
      sel.append(el('option', { value: p.id }, `${p.title} (${p.niche})`));
    }
    if (pending && (projs || []).some((p) => p.id === pending)) {
      sel.value = pending;
      delete sel.dataset.pendingValue;
    }
  } catch (_) {}
}

async function refreshPresets() {
  const api = bgApi();
  if (!api) return;
  try {
    BG.presets = await api.listPresets();
    const sel = $('bg-preset-select');
    if (sel) {
      sel.replaceChildren(el('option', { value: '' }, '— Pilih Style Preset —'));
      for (const p of BG.presets) {
        sel.append(el('option', { value: p.id }, `${p.name} (${p.category})`));
      }
    }
    const list = $('bg-presets-list');
    if (list) {
      list.replaceChildren(
        ...BG.presets.map((p) =>
          el(
            'div',
            { class: 'dash-item' },
            el('div', {}, [
              el('strong', {}, `${p.name}${p.is_default ? ' ★' : ''}`),
              el('div', { class: 'hint' }, `${p.category} · ${p.prompt_template.slice(0, 75)}`),
            ]),
            el(
              'button',
              {
                class: 'ghost sm',
                type: 'button',
                onclick: () => {
                  if ($('bg-style')) $('bg-style').value = p.name;
                  if ($('bg-custom-prompt')) $('bg-custom-prompt').value = p.prompt_template;
                  switchBgTab('generator');
                  toast(`Preset "${p.name}" diterapkan`);
                },
              },
              'Pakai',
            ),
          ),
        ),
      );
    }
  } catch (_) {}
}

async function refreshLibrary() {
  const api = bgApi();
  const list = $('bg-lib-list');
  if (!api || !list) return;
  try {
    const assets = await api.listAssets(60);
    if (!assets.length) {
      list.replaceChildren(el('p', { class: 'hint' }, 'Belum ada background di library.'));
      return;
    }
    list.replaceChildren(
      ...assets.map((a) =>
        el(
          'div',
          { class: 'dash-item' },
          el('div', {}, [
            el('strong', {}, `${a.provider.toUpperCase()} · ${a.width}×${a.height} (${a.duration.toFixed(1)}s)`),
            el('div', { class: 'hint' }, `${a.license_metadata || 'Local'} ${a.attribution ? `· ${a.attribution}` : ''}`),
          ]),
          el('div', { class: 'row', style: 'gap:6px' }, [
            el('button', {
              class: 'ghost sm',
              type: 'button',
              onclick: () => {
                BG.currentAsset = a;
                setPreviewVideo(a.local_path, `${a.provider} · ${a.width}×${a.height}`);
                switchBgTab('generator');
              },
            }, 'Preview'),
            el('button', {
              class: 'pri sm',
              type: 'button',
              onclick: async () => {
                const qid = $('bg-quote-proj-target')?.value;
                if (!qid) return toast('Pilih Project AI Quote Video target di tab Generator dulu.', true);
                try {
                  await api.attachToQuote(a.id, qid);
                  toast('Background dipasang ke project AI Quote Video!');
                } catch (e) {
                  toast(String(e), true);
                }
              },
            }, 'Pasang ke Quote'),
            el('button', {
              class: 'ghost sm',
              type: 'button',
              onclick: async () => {
                try {
                  await api.deleteAsset(a.id);
                  toast('Background dihapus');
                  refreshLibrary();
                } catch (e) {
                  toast(String(e), true);
                }
              },
            }, 'Hapus'),
          ]),
        ),
      ),
    );
  } catch (_) {}
}

async function refreshHistory() {
  const api = bgApi();
  const list = $('bg-hist-list');
  if (!api || !list) return;
  try {
    const jobs = await api.listJobs(40);
    if (!jobs.length) {
      list.replaceChildren(el('p', { class: 'hint' }, 'Belum ada riwayat generasi background.'));
      return;
    }
    list.replaceChildren(
      ...jobs.map((j) =>
        el(
          'div',
          { class: 'dash-item' },
          el('div', {}, [
            el('strong', {}, `${j.generation_type} · ${j.provider} (${j.status.toUpperCase()})`),
            el('div', { class: 'hint' }, `${j.prompt.slice(0, 90)} · ${j.created_at}`),
            j.error_message ? el('div', { class: 'hint', style: 'color:#fb7185' }, j.error_message) : null,
          ]),
          el('button', {
            class: 'ghost sm',
            type: 'button',
            onclick: async () => {
              try {
                const bundle = await api.getProject(j.background_project_id);
                if (bundle.assets?.[0]) {
                  BG.currentBundle = bundle;
                  BG.currentAsset = bundle.assets[0];
                  setPreviewVideo(bundle.assets[0].local_path, `${bundle.project.style} · ${bundle.project.aspect_ratio}`);
                  switchBgTab('generator');
                } else {
                  toast('Job ini belum memiliki file hasil.', true);
                }
              } catch (e) {
                toast(String(e), true);
              }
            },
          }, 'Buka'),
        ),
      ),
    );
  } catch (_) {}
}

async function refreshProvidersAndPresets() {
  await refreshPresets();
  const api = bgApi();
  const list = $('bg-providers-list');
  if (!api || !list) return;
  try {
    const provs = await api.listProviders();
    list.replaceChildren(
      ...provs.map((p) => {
        const chk = el('input', { type: 'checkbox' });
        chk.checked = p.enabled;
        chk.onchange = async () => {
          await api.updateProvider(p.provider_name, chk.checked, p.configuration);
          toast(`Provider ${p.provider_name} ${chk.checked ? 'diaktifkan' : 'dinonaktifkan'}`);
        };
        return el(
          'div',
          { class: 'dash-item' },
          el('div', {}, [
            el('strong', {}, `${p.provider_name} (${p.provider_type})`),
            el('div', { class: 'hint' }, JSON.stringify(p.configuration)),
          ]),
          chk,
        );
      }),
    );
  } catch (_) {}
}

function stopPoll() {
  clearInterval(BG.pollTimer);
  BG.pollTimer = null;
}

async function runGenerate() {
  const api = bgApi();
  if (!api) return;
  const durSel = $('bg-duration')?.value || '15';
  const duration = durSel === 'custom' ? Number($('bg-duration-custom')?.value || 15) : Number(durSel);

  const req = {
    quote_project_id: $('bg-quote-proj-target')?.value || null,
    quote_text: $('bg-quote-text')?.value?.trim() || 'Tetap melangkah walau pelan menuju tujuanmu.',
    theme: $('bg-theme')?.value || 'Auto',
    mood: $('bg-mood')?.value || 'Inspirational',
    style: $('bg-style')?.value || 'Motivational',
    custom_prompt: $('bg-custom-prompt')?.value?.trim() || null,
    generation_mode: $('bg-mode')?.value || 'hybrid',
    aspect_ratio: $('bg-ratio')?.value || '9:16',
    duration: Math.max(5, Math.min(180, duration || 15)),
    resolution: $('bg-resolution')?.value || '1080p',
    fps: Number($('bg-fps')?.value || 30),
    motion_effect: $('bg-motion')?.value || 'slow_zoom_in',
    source_image_path: $('bg-source-image')?.value?.trim() || null,
    enhancement: {
      dark_overlay: Number($('bg-dark-overlay')?.value ?? 0.25),
      blur: Number($('bg-blur')?.value ?? 0),
      saturation: Number($('bg-sat')?.value ?? 1.1),
      auto_loop: Boolean($('bg-auto-loop')?.checked),
      vignette: Boolean($('bg-vignette')?.checked),
      film_grain: Boolean($('bg-grain')?.checked),
      slow_motion: Boolean($('bg-slowmo')?.checked),
    },
  };

  $('bg-generate-btn').disabled = true;
  $('bg-cancel-btn')?.classList.remove('hidden');
  if ($('bg-progress-pill')) $('bg-progress-pill').textContent = 'Memulai…';

  stopPoll();
  BG.pollTimer = setInterval(async () => {
    try {
      const st = await api.getProgress();
      if ($('bg-progress-pill') && st.detail) {
        $('bg-progress-pill').textContent = `${Math.round(st.percent)}% · ${st.detail}`;
      }
    } catch (_) {}
  }, 600);

  try {
    const bundle = await api.generate(req);
    BG.currentBundle = bundle;
    if (bundle.assets?.[0]) {
      BG.currentAsset = bundle.assets[0];
      await setPreviewVideo(
        bundle.assets[0].local_path,
        `${bundle.project.aspect_ratio} · ${bundle.project.resolution} · ${bundle.project.fps}fps`,
      );
    }
    if ($('bg-prompt-preview') && bundle.prompt_bundle) {
      $('bg-prompt-preview').textContent = `Prompt AI: ${bundle.prompt_bundle.main_prompt}`;
    }
    if ($('bg-progress-pill')) $('bg-progress-pill').textContent = 'Selesai';
    toast('Background video berhasil dibuat!');
    refreshLibrary();
    refreshHistory();
  } catch (e) {
    if ($('bg-progress-pill')) $('bg-progress-pill').textContent = 'Gagal';
    toast(String(e), true);
  } finally {
    stopPoll();
    $('bg-generate-btn').disabled = false;
    $('bg-cancel-btn')?.classList.add('hidden');
  }
}

document.querySelectorAll('#bg-tabs .qv-tab').forEach((b) => {
  b.addEventListener('click', () => switchBgTab(b.dataset.bgTab));
});

$('bg-generate-btn')?.addEventListener('click', runGenerate);
$('bg-regen-btn')?.addEventListener('click', runGenerate);
$('bg-cancel-btn')?.addEventListener('click', async () => {
  await bgApi()?.cancel();
  toast('Membatalkan generasi background…');
});

$('bg-preset-select')?.addEventListener('change', (e) => {
  const p = BG.presets.find((x) => x.id === e.target.value);
  if (!p) return;
  if ($('bg-style')) $('bg-style').value = p.name;
  if ($('bg-custom-prompt')) $('bg-custom-prompt').value = p.prompt_template;
  toast(`Preset "${p.name}" dipilih`);
});

$('bg-pick-img-btn')?.addEventListener('click', async () => {
  const p = await K.pickImage?.();
  if (p && $('bg-source-image')) $('bg-source-image').value = p;
});

$('bg-dark-overlay')?.addEventListener('input', (e) => {
  if ($('bg-dark-val')) $('bg-dark-val').textContent = `${Math.round(Number(e.target.value) * 100)}%`;
});
$('bg-blur')?.addEventListener('input', (e) => {
  if ($('bg-blur-val')) $('bg-blur-val').textContent = String(e.target.value);
});
$('bg-sat')?.addEventListener('input', (e) => {
  if ($('bg-sat-val')) $('bg-sat-val').textContent = Number(e.target.value).toFixed(2);
});

$('bg-play-pause-btn')?.addEventListener('click', () => {
  const v = $('bg-preview-video');
  if (!v || v.classList.contains('hidden')) return;
  if (v.paused) v.play(); else v.pause();
});
$('bg-open-file-btn')?.addEventListener('click', () => {
  if (BG.currentAsset?.local_path) K.showItem?.(BG.currentAsset.local_path);
});
$('bg-attach-btn')?.addEventListener('click', async () => {
  const qid = $('bg-quote-proj-target')?.value;
  if (!BG.currentAsset?.id) return toast('Generate atau pilih background dulu.', true);
  if (!qid) return toast('Pilih Project AI Quote Video target terlebih dahulu.', true);
  try {
    await bgApi()?.attachToQuote(BG.currentAsset.id, qid);
    toast('Background berhasil dipasang ke AI Quote Video!');
  } catch (e) {
    toast(String(e), true);
  }
});

$('bg-stock-search-btn')?.addEventListener('click', async () => {
  const q = $('bg-stock-q')?.value?.trim();
  if (!q) return toast('Masukkan kata kunci pencarian stock footage.', true);
  const box = $('bg-stock-results');
  if (box) box.replaceChildren(el('p', { class: 'hint' }, 'Mencari stock footage…'));
  try {
    const items = await bgApi()?.searchStock(
      q,
      $('bg-stock-prov')?.value || 'all',
      $('bg-stock-ratio')?.value || '9:16',
      4,
    );
    if (!items?.length) {
      box.replaceChildren(el('p', { class: 'hint' }, 'Tidak ada hasil ditemukan atau API key belum diisi di tab Presets & Providers.'));
      return;
    }
    box.replaceChildren(
      ...items.map((it) =>
        el(
          'div',
          { class: 'dash-item' },
          el('div', { class: 'row', style: 'gap:10px;min-width:0' }, [
            it.preview_image_url
              ? el('img', { src: it.preview_image_url, alt: it.title, style: 'width:52px;height:68px;object-fit:cover;border-radius:6px' })
              : null,
            el('div', {}, [
              el('strong', {}, `${it.provider.toUpperCase()} · ${it.width}×${it.height} (${it.duration_s.toFixed(0)}s)`),
              el('div', { class: 'hint' }, `${it.attribution}`),
              el('div', { class: 'hint', style: 'font-size:11px' }, it.license),
            ]),
          ]),
          el('div', { class: 'row', style: 'gap:6px' }, [
            it.source_page_url
              ? el('button', { class: 'ghost sm', type: 'button', onclick: () => K.openExternal?.(it.source_page_url) }, 'Preview ↗')
              : null,
            el('button', {
              class: 'pri sm',
              type: 'button',
              onclick: async () => {
                try {
                  toast('Mengunduh stock footage…');
                  const asset = await bgApi()?.downloadStock(it, null);
                  BG.currentAsset = asset;
                  setPreviewVideo(asset.local_path, `${asset.provider} · ${asset.width}×${asset.height}`);
                  toast('Stock footage tersimpan di Library!');
                  refreshLibrary();
                } catch (e) {
                  toast(String(e), true);
                }
              },
            }, 'Download'),
          ]),
        ),
      ),
    );
  } catch (e) {
    box.replaceChildren(el('p', { class: 'hint' }, String(e)));
  }
});

$('bg-lib-refresh')?.addEventListener('click', refreshLibrary);
$('bg-hist-refresh')?.addEventListener('click', refreshHistory);
$('bg-create-pre-btn')?.addEventListener('click', async () => {
  try {
    await bgApi()?.createPreset(
      $('bg-new-pre-name')?.value || '',
      $('bg-new-pre-cat')?.value || 'Custom',
      $('bg-new-pre-prompt')?.value || '',
      {},
    );
    toast('Preset baru disimpan!');
    refreshPresets();
  } catch (e) {
    toast(String(e), true);
  }
});
$('bg-save-key-btn')?.addEventListener('click', async () => {
  try {
    await bgApi()?.saveProviderKey($('bg-key-prov')?.value || 'pexels', $('bg-key-val')?.value || '');
    if ($('bg-key-val')) $('bg-key-val').value = '';
    toast('API key disimpan aman di OS Credential Manager!');
  } catch (e) {
    toast(String(e), true);
  }
});

hooks.loadBackgroundGenerator = loadBackgroundGenerator;
