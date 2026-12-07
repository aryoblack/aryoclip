import { $, K, S, api, el, hooks, isWeb, toast } from './core.js';

const BASE = '/api/autoclipper/v1';

const AC = {
  editingId: null,
  activeCampaignId: null,
  jobTimer: null,
  pickedFilePath: '',
};

function splitCsv(val) {
  return (val || '').split(',').map((s) => s.trim()).filter(Boolean);
}

// ---------- Campaign Manager ----------

export async function loadCampaigns() {
  await Promise.all([loadTemplates(), loadUsage(), renderCampaignList(), loadSessionsForSource()]);
  if (AC.activeCampaignId) {
    await refreshCampaignDetail(AC.activeCampaignId);
  }
}

async function loadTemplates() {
  const sel = $('ac-camp-tpl');
  if (!sel) return;
  try {
    const res = await api(`${BASE}/templates`);
    const cur = sel.value;
    sel.replaceChildren();
    for (const t of res.templates || []) {
      sel.append(el('option', { value: t.id }, `${t.name} (${t.aspect_ratio})`));
    }
    if (cur) sel.value = cur;
  } catch { /* abaikan */ }
}

async function loadUsage() {
  const pill = $('ac-ai-cost');
  if (!pill) return;
  try {
    const res = await api(`${BASE}/ai/usage?limit=20`);
    const tot = res.totals || {};
    pill.textContent = `AI Usage: ${tot.total_tokens || 0} token ($${Number(tot.estimated_cost_usd || 0).toFixed(4)})`;
  } catch { /* abaikan */ }
}

async function loadSessionsForSource() {
  const sel = $('ac-src-session');
  if (!sel) return;
  try {
    const res = await api('/sessions?limit=40');
    sel.replaceChildren(el('option', { value: '' }, 'Pilih sesi video yang sudah ada…'));
    for (const s of res.sessions || []) {
      sel.append(el('option', { value: s.id }, `${s.title || s.source_url || s.id.slice(0, 8)} [${s.stage}]`));
    }
  } catch { /* abaikan */ }
}

function resetCampaignForm() {
  AC.editingId = null;
  if ($('ac-camp-form-title')) $('ac-camp-form-title').textContent = 'Buat Campaign Baru';
  if ($('ac-camp-create')) $('ac-camp-create').textContent = '+ Buat Campaign';
  $('ac-camp-cancel-edit')?.classList.add('hidden');
  if ($('ac-camp-name')) $('ac-camp-name').value = '';
  if ($('ac-camp-desc')) $('ac-camp-desc').value = '';
  if ($('ac-camp-cron')) $('ac-camp-cron').value = '';
  if ($('ac-camp-limit')) $('ac-camp-limit').value = '5';
  if ($('ac-camp-min')) $('ac-camp-min').value = '20';
  if ($('ac-camp-max')) $('ac-camp-max').value = '60';
  if ($('ac-camp-tags')) $('ac-camp-tags').value = '';
  if ($('ac-camp-mentions')) $('ac-camp-mentions').value = '';
  if ($('ac-plat-yt')) $('ac-plat-yt').checked = true;
  if ($('ac-plat-tt')) $('ac-plat-tt').checked = false;
  if ($('ac-plat-ig')) $('ac-plat-ig').checked = false;
  if ($('ac-camp-qc')) $('ac-camp-qc').checked = true;
}

function startEditCampaign(c) {
  AC.editingId = c.id;
  const r = c.rules || {};
  const ed = r.editing_rules || {};
  if ($('ac-camp-form-title')) $('ac-camp-form-title').textContent = `Edit Campaign: ${c.name}`;
  if ($('ac-camp-create')) $('ac-camp-create').textContent = 'Simpan Perubahan';
  $('ac-camp-cancel-edit')?.classList.remove('hidden');
  if ($('ac-camp-name')) $('ac-camp-name').value = c.name || '';
  if ($('ac-camp-desc')) $('ac-camp-desc').value = c.description || '';
  if ($('ac-camp-cron')) $('ac-camp-cron').value = c.schedule_cron || '';
  if ($('ac-camp-limit')) $('ac-camp-limit').value = String(c.output_limit || 5);
  if ($('ac-camp-tpl') && ed.template_id) $('ac-camp-tpl').value = ed.template_id;
  if ($('ac-camp-min')) $('ac-camp-min').value = String(r.min_duration_s || 20);
  if ($('ac-camp-max')) $('ac-camp-max').value = String(r.max_duration_s || 60);
  if ($('ac-camp-tags')) $('ac-camp-tags').value = (r.required_hashtags || []).join(', ');
  if ($('ac-camp-mentions')) $('ac-camp-mentions').value = (r.required_mentions || []).join(', ');
  const plats = c.target_platforms || [];
  if ($('ac-plat-yt')) $('ac-plat-yt').checked = plats.includes('youtube');
  if ($('ac-plat-tt')) $('ac-plat-tt').checked = plats.includes('tiktok');
  if ($('ac-plat-ig')) $('ac-plat-ig').checked = plats.includes('instagram');
  if ($('ac-camp-qc')) $('ac-camp-qc').checked = Boolean(r.qc_strict ?? 1);
}

async function renderCampaignList() {
  const box = $('ac-camp-list');
  if (!box) return;
  try {
    const res = await api(`${BASE}/campaigns`);
    const list = res.campaigns || [];
    if (!list.length) {
      box.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada campaign AI Auto Clipper. Buat campaign baru di atas.')));
      return;
    }
    box.replaceChildren(
      ...list.map((c) => {
        const r = c.rules || {};
        const tags = (r.required_hashtags || []).join(' ');
        const mentions = (r.required_mentions || []).join(' ');
        const plats = (c.target_platforms || []).map((p) => p.toUpperCase()).join(', ');
        const pillCls = c.status === 'active' ? 'badge-pill ok' : c.status === 'paused' ? 'badge-pill' : 'badge-pill';
        return el(
          'div',
          { class: 'dash-row' },
          el(
            'div',
            { class: 'grow min0' },
            el('div', { class: 'row', style: 'gap:8px' }, el('span', { class: 'dash-row-title clamp1' }, c.name), el('span', { class: pillCls }, c.status)),
            el(
              'div',
              { class: 'dash-row-meta' },
              `${plats || 'YOUTUBE'} · ${r.min_duration_s || 20}–${r.max_duration_s || 60}d · Maks ${c.output_limit} klip · ${(c.sources || []).length} sumber · ${c.clips_count || 0} klip${c.schedule_cron ? ' · Jadwal: ' + c.schedule_cron : ''}${tags ? ' · ' + tags : ''}${mentions ? ' ' + mentions : ''}`,
            ),
          ),
          el('button', { class: 'pri sm', type: 'button', onclick: () => openCampaignDetail(c.id) }, 'Kelola & Sumber'),
          el('button', { class: 'ghost sm', type: 'button', onclick: () => startEditCampaign(c) }, 'Edit'),
          el(
            'button',
            {
              class: 'ghost sm',
              type: 'button',
              onclick: async () => {
                const nextStatus = c.status === 'active' ? 'paused' : 'active';
                await api(`${BASE}/campaigns/${c.id}`, { method: 'PUT', body: { status: nextStatus } });
                toast(`Status campaign diubah ke ${nextStatus}`);
                renderCampaignList();
              },
            },
            c.status === 'active' ? 'Jeda' : 'Aktifkan',
          ),
          el(
            'button',
            {
              class: 'ghost sm',
              type: 'button',
              onclick: async () => {
                if (!window.confirm(`Hapus campaign "${c.name}" beserta seluruh aturannya?`)) return;
                await api(`${BASE}/campaigns/${c.id}`, { method: 'DELETE' });
                if (AC.activeCampaignId === c.id) {
                  AC.activeCampaignId = null;
                  $('ac-camp-detail')?.classList.add('hidden');
                }
                toast('Campaign dihapus');
                renderCampaignList();
              },
            },
            'Hapus',
          ),
        );
      }),
    );
  } catch { /* abaikan */ }
}

async function openCampaignDetail(cid) {
  AC.activeCampaignId = cid;
  $('ac-camp-detail')?.classList.remove('hidden');
  await refreshCampaignDetail(cid);
}

async function refreshCampaignDetail(cid) {
  const [campRes, clipsRes] = await Promise.all([
    api(`${BASE}/campaigns/${cid}`),
    api(`${BASE}/campaigns/${cid}/clips`),
  ]);
  const c = campRes.campaign;
  if ($('ac-detail-title')) $('ac-detail-title').textContent = `Detail Campaign: ${c.name}`;
  if ($('ac-detail-meta')) {
    $('ac-detail-meta').textContent = `${c.description || 'Tanpa deskripsi'} · Target: ${(c.target_platforms || []).join(', ')} · QC Ketat: ${(c.rules?.qc_strict ?? 1) ? 'Ya' : 'Tidak'}`;
  }

  const srcBox = $('ac-src-list');
  if (srcBox) {
    const srcs = c.sources || [];
    if (!srcs.length) {
      srcBox.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada sumber video. Tambahkan URL, File Lokal, atau Sesi Existing di atas.')));
    } else {
      srcBox.replaceChildren(
        ...srcs.map((s) =>
          el(
            'div',
            { class: 'dash-row' },
            el(
              'div',
              { class: 'grow min0' },
              el('div', { class: 'dash-row-title clamp1' }, s.source_uri),
              el('div', { class: 'dash-row-meta' }, `${s.source_type.toUpperCase()} · Status: ${s.status} · Izin: ${s.license_verified ? 'Terverifikasi' : 'Belum'}`),
            ),
            el(
              'button',
              {
                class: 'ghost sm',
                type: 'button',
                onclick: async () => {
                  const res = await api(`${BASE}/campaigns/${cid}/sources/${s.id}/ingest`, { method: 'POST' });
                  toast('Sumber diantrekan untuk akuisisi & analisis');
                  pollAcJob(res.job.id, cid);
                },
              },
              'Proses',
            ),
            el(
              'button',
              {
                class: 'ghost sm',
                type: 'button',
                onclick: async () => {
                  if (!window.confirm('Hapus sumber video ini dari campaign?')) return;
                  await api(`${BASE}/campaigns/${cid}/sources/${s.id}`, { method: 'DELETE' });
                  toast('Sumber dihapus');
                  refreshCampaignDetail(cid);
                  renderCampaignList();
                },
              },
              'Hapus',
            ),
          ),
        ),
      );
    }
  }

  const clipsBox = $('ac-camp-clips');
  if (clipsBox) {
    const clips = clipsRes.clips || [];
    if (!clips.length) {
      clipsBox.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada klip dihasilkan. Tambahkan sumber lalu klik "Jalankan Campaign".')));
    } else {
      clipsBox.replaceChildren(
        ...clips.map((cl) =>
          el(
            'div',
            { class: 'queue-item' },
            el(
              'div',
              { class: 'row between' },
              el('b', { class: 'clamp1' }, cl.meta_title || cl.hook_title || `Klip #${cl.rank}`),
              el('span', { class: cl.status === 'done' ? 'badge-pill ok' : 'badge-pill' }, `${cl.status} · Skor ${Math.round(cl.ai_total_score || cl.score_total || 0)}`),
            ),
            el('div', { class: 'dash-row-meta' }, `${Number(cl.start_s).toFixed(1)}s–${Number(cl.end_s).toFixed(1)}s · ${(cl.hashtags || []).join(' ')}`),
            el(
              'div',
              { class: 'row' },
              el(
                'button',
                {
                  class: 'ghost sm',
                  type: 'button',
                  onclick: async () => {
                    const tplId = c.rules?.editing_rules?.template_id || 'ac-tpl-podcast';
                    const r = await api(`${BASE}/clips/${cl.id}/auto-edit-async`, { method: 'POST', body: { template_id: tplId } });
                    toast('Render 9:16 & thumbnail diantrekan');
                    pollAcJob(r.job.id, cid);
                  },
                },
                'Auto-Edit 9:16',
              ),
              el(
                'button',
                {
                  class: 'ghost sm',
                  type: 'button',
                  onclick: async () => {
                    const qr = await api(`${BASE}/clips/${cl.id}/qc`, { method: 'POST', body: { campaign_id: cid } });
                    const qc = qr.qc;
                    const qbox = $('ac-qc-box');
                    if (qbox) {
                      qbox.textContent = qc.passed
                        ? `QC LOLOS (${qc.checks.length} pemeriksaan OK · hash ${qc.file_hash})`
                        : `QC GAGAL: ${(qc.errors || []).join(' | ')}`;
                      qbox.className = qc.passed ? 'hint ok mt' : 'hint bad mt';
                    }
                  },
                },
                'Cek QC',
              ),
              el(
                'button',
                {
                  class: 'ghost sm',
                  type: 'button',
                  onclick: () => hooks.openSession?.(cl.session_id),
                },
                'Buka Sesi',
              ),
              cl.status === 'done'
                ? el(
                    'button',
                    {
                      class: 'pri sm',
                      type: 'button',
                      onclick: async () => {
                        hooks.show?.('publishing');
                        await loadPublishing();
                        if ($('ac-pub-clip')) $('ac-pub-clip').value = cl.id;
                        if ($('ac-pub-title')) $('ac-pub-title').value = cl.meta_caption || cl.meta_title || cl.hook_title || '';
                      },
                    },
                    'Publish',
                  )
                : null,
            ),
          ),
        ),
      );
    }
  }
}

async function pollAcJob(jobId, cid) {
  clearTimeout(AC.jobTimer);
  const st = $('ac-camp-job-status');
  try {
    const res = await api(`${BASE}/jobs/${jobId}`);
    const j = res.job;
    if (st) {
      st.textContent = `${j.current_step} (${Math.round(j.progress || 0)}%)`;
      st.className = j.status === 'failed' ? 'hint bad' : 'hint ok';
    }
    if (j.status === 'pending' || j.status === 'running' || j.status === 'retry_wait') {
      AC.jobTimer = setTimeout(() => pollAcJob(jobId, cid), 1200);
      return;
    }
    if (j.status === 'completed') {
      toast('Pemrosesan AI Auto Clipper selesai!');
      if (cid) await refreshCampaignDetail(cid);
      await Promise.all([renderCampaignList(), loadUsage()]);
    } else if (j.status === 'failed') {
      toast(j.last_error || 'Pemrosesan gagal', true);
    }
  } catch { /* abaikan */ }
}

$('ac-camp-cancel-edit')?.addEventListener('click', resetCampaignForm);

$('ac-camp-create')?.addEventListener('click', async () => {
  const name = ($('ac-camp-name')?.value || '').trim();
  if (!name) return toast('Isi nama campaign terlebih dahulu', true);
  const plats = [];
  if ($('ac-plat-yt')?.checked) plats.push('youtube');
  if ($('ac-plat-tt')?.checked) plats.push('tiktok');
  if ($('ac-plat-ig')?.checked) plats.push('instagram');
  if (!plats.length) return toast('Pilih minimal 1 target platform', true);

  const minD = Number($('ac-camp-min')?.value || 20);
  const maxD = Number($('ac-camp-max')?.value || 60);
  if (minD > maxD) return toast('Durasi minimal tidak boleh melebihi durasi maksimal', true);

  const payload = {
    name,
    description: ($('ac-camp-desc')?.value || '').trim(),
    status: AC.editingId ? undefined : 'active',
    schedule_cron: $('ac-camp-cron')?.value || '',
    target_platforms: plats,
    output_limit: Number($('ac-camp-limit')?.value || 5),
    rules: {
      min_duration_s: minD,
      max_duration_s: maxD,
      required_hashtags: splitCsv($('ac-camp-tags')?.value),
      required_mentions: splitCsv($('ac-camp-mentions')?.value),
      qc_strict: Boolean($('ac-camp-qc')?.checked),
      editing_rules: { template_id: $('ac-camp-tpl')?.value || 'ac-tpl-podcast' },
    },
  };

  try {
    if (AC.editingId) {
      await api(`${BASE}/campaigns/${AC.editingId}`, { method: 'PUT', body: payload });
      toast(`Campaign "${name}" diperbarui`);
      if (AC.activeCampaignId === AC.editingId) await refreshCampaignDetail(AC.editingId);
    } else {
      const created = await api(`${BASE}/campaigns`, { method: 'POST', body: payload });
      toast(`Campaign "${name}" dibuat`);
      openCampaignDetail(created.campaign.id);
    }
    resetCampaignForm();
    renderCampaignList();
  } catch (err) {
    toast(err.message || 'Gagal menyimpan campaign', true);
  }
});

$('ac-src-type')?.addEventListener('change', () => {
  const t = $('ac-src-type')?.value || 'url';
  $('ac-src-uri')?.classList.toggle('hidden', t === 'session');
  $('ac-src-pick')?.classList.toggle('hidden', t !== 'file');
  $('ac-src-session')?.classList.toggle('hidden', t !== 'session');
  if ($('ac-src-uri')) {
    $('ac-src-uri').placeholder = t === 'file' ? 'Pilih file video lokal…' : 'https://youtube.com/watch?v=...';
  }
});

$('ac-src-pick')?.addEventListener('click', async () => {
  const f = await K.pickVideo();
  if (!f) return;
  let fp = f;
  if (isWeb && typeof f !== 'string') {
    const fd = new FormData();
    fd.append('file', f);
    const up = await fetch('/api/web-upload/video', { method: 'POST', body: fd });
    if (!up.ok) return toast('Gagal mengunggah file video', true);
    fp = (await up.json()).path;
  }
  AC.pickedFilePath = fp;
  if ($('ac-src-uri')) $('ac-src-uri').value = fp;
});

$('ac-src-add')?.addEventListener('click', async () => {
  if (!AC.activeCampaignId) return toast('Pilih campaign terlebih dahulu', true);
  const t = $('ac-src-type')?.value || 'url';
  const lic = Boolean($('ac-src-lic')?.checked);
  let body;
  if (t === 'session') {
    const sid = $('ac-src-session')?.value || '';
    if (!sid) return toast('Pilih sesi video existing', true);
    body = { source_type: 'file', source_uri: '', session_id: sid, license_verified: lic };
  } else {
    const uri = ($('ac-src-uri')?.value || '').trim();
    if (!uri) return toast('Isi URL atau pilih file video', true);
    body = { source_type: t, source_uri: uri, license_verified: lic };
  }
  try {
    await api(`${BASE}/campaigns/${AC.activeCampaignId}/sources`, { method: 'POST', body });
    if ($('ac-src-uri')) $('ac-src-uri').value = '';
    toast('Sumber video ditambahkan ke campaign');
    await Promise.all([refreshCampaignDetail(AC.activeCampaignId), renderCampaignList()]);
  } catch (err) {
    toast(err.message || 'Gagal menambah sumber', true);
  }
});

$('ac-camp-run-btn')?.addEventListener('click', async () => {
  if (!AC.activeCampaignId) return;
  try {
    const res = await api(`${BASE}/campaigns/${AC.activeCampaignId}/run-async`, {
      method: 'POST',
      body: { auto_edit: true, run_qc: true },
    });
    toast('Campaign dijalankan di background queue');
    pollAcJob(res.job.id, AC.activeCampaignId);
  } catch (err) {
    toast(err.message || 'Gagal menjalankan campaign', true);
  }
});

hooks.loadCampaigns = loadCampaigns;

// ---------- Publishing Center ----------

export async function loadPublishing() {
  await Promise.all([renderPubAccounts(), renderPubJobs(), loadPublishableClips()]);
}

async function loadPublishableClips() {
  const sel = $('ac-pub-clip');
  if (!sel) return;
  try {
    const sessRes = await api('/sessions?limit=25');
    const sessions = sessRes.sessions || [];
    const cur = sel.value;
    sel.replaceChildren(el('option', { value: '' }, 'Pilih klip hasil render (MP4)…'));
    for (const s of sessions) {
      const det = await api(`/sessions/${s.id}`).catch(() => null);
      for (const cl of det?.clips || []) {
        if (cl.status === 'done' && cl.output_path) {
          sel.append(el('option', { value: cl.id }, `${cl.hook_title || 'Klip #' + cl.rank} (${s.title || s.id.slice(0, 6)})`));
        }
      }
    }
    if (cur) sel.value = cur;
  } catch { /* abaikan */ }
}

async function renderPubAccounts() {
  const box = $('ac-pub-accounts');
  const accSel = $('ac-pub-acc-sel');
  if (!box) return;
  try {
    const res = await api(`${BASE}/publishing/accounts`);
    const list = res.accounts || [];
    if (accSel) {
      const cur = accSel.value;
      accSel.replaceChildren(el('option', { value: '' }, 'Pilih akun tujuan…'));
      for (const a of list) {
        accSel.append(el('option', { value: a.id }, `${a.account_label} (${a.platform.toUpperCase()})`));
      }
      if (cur) accSel.value = cur;
    }
    if (!list.length) {
      box.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada akun platform terhubung.')));
      return;
    }
    box.replaceChildren(
      ...list.map((a) =>
        el(
          'div',
          { class: 'dash-row' },
          el(
            'div',
            { class: 'grow min0' },
            el('div', { class: 'dash-row-title clamp1' }, `${a.account_label} (${a.platform.toUpperCase()})`),
            el('div', { class: 'dash-row-meta' }, `Status: ${a.status} · Token: ${a.has_token ? 'Tersimpan aman' : 'Kosong'}`),
          ),
          el(
            'button',
            {
              class: 'ghost sm',
              type: 'button',
              onclick: async () => {
                if (!window.confirm(`Putuskan akun "${a.account_label}"?`)) return;
                await api(`${BASE}/publishing/accounts/${a.id}`, { method: 'DELETE' });
                toast('Akun diputuskan');
                renderPubAccounts();
              },
            },
            'Putuskan',
          ),
        ),
      ),
    );
  } catch { /* abaikan */ }
}

async function renderPubJobs() {
  const box = $('ac-pub-jobs');
  if (!box) return;
  try {
    const res = await api(`${BASE}/publishing/jobs`);
    const list = res.jobs || [];
    if (!list.length) {
      box.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada antrean publishing.')));
      return;
    }
    box.replaceChildren(
      ...list.map((j) =>
        el(
          'div',
          { class: 'dash-row' },
          el(
            'div',
            { class: 'grow min0' },
            el('div', { class: 'dash-row-title clamp1' }, `${j.hook_title || j.clip_id || '-'} · ${j.platform.toUpperCase()}`),
            el(
              'div',
              { class: 'dash-row-meta' },
              `${j.status} · Percobaan ${j.attempts}/${j.max_attempts}${j.scheduled_at ? ' · Jadwal: ' + j.scheduled_at : ''}${j.last_error ? ' · ' + j.last_error : ''}`,
            ),
          ),
          el(
            'button',
            {
              class: 'ghost sm',
              type: 'button',
              onclick: async () => {
                const lr = await api(`${BASE}/publishing/jobs/${j.id}/logs`);
                const pre = $('ac-pub-logs');
                if (pre) {
                  pre.textContent = (lr.logs || []).map((l) => `[${l.created_at}] ${l.level.toUpperCase()}: ${l.message}`).join('\n') || 'Belum ada log.';
                  pre.classList.remove('hidden');
                }
              },
            },
            'Log',
          ),
          j.status === 'failed'
            ? el(
                'button',
                {
                  class: 'ghost sm',
                  type: 'button',
                  onclick: async () => {
                    await api(`${BASE}/publishing/jobs/${j.id}/retry`, { method: 'POST' });
                    toast('Job di-retry');
                    renderPubJobs();
                  },
                },
                'Retry',
              )
            : null,
          j.status === 'pending' || j.status === 'retry_wait'
            ? el(
                'button',
                {
                  class: 'ghost sm',
                  type: 'button',
                  onclick: async () => {
                    await api(`${BASE}/publishing/jobs/${j.id}/cancel`, { method: 'POST' });
                    toast('Job dibatalkan');
                    renderPubJobs();
                  },
                },
                'Batal',
              )
            : null,
        ),
      ),
    );
  } catch { /* abaikan */ }
}

$('ac-pub-connect')?.addEventListener('click', async () => {
  const label = ($('ac-pub-label')?.value || '').trim();
  const token = ($('ac-pub-token')?.value || '').trim();
  if (!label || !token) return toast('Isi label akun dan token OAuth', true);
  try {
    await api(`${BASE}/publishing/accounts`, {
      method: 'POST',
      body: {
        platform: $('ac-pub-plat')?.value || 'youtube',
        account_label: label,
        external_account_id: ($('ac-pub-ext')?.value || '').trim(),
        access_token: token,
      },
    });
    if ($('ac-pub-label')) $('ac-pub-label').value = '';
    if ($('ac-pub-token')) $('ac-pub-token').value = '';
    toast(`Akun "${label}" terhubung`);
    renderPubAccounts();
  } catch (err) {
    toast(err.message || 'Gagal menghubungkan akun', true);
  }
});

$('ac-pub-submit')?.addEventListener('click', async () => {
  const clipId = $('ac-pub-clip')?.value || '';
  const accId = $('ac-pub-acc-sel')?.value || '';
  if (!clipId || !accId) return toast('Pilih klip dan akun tujuan terlebih dahulu', true);
  const rawSched = ($('ac-pub-sched')?.value || '').trim();
  const schedIso = rawSched ? new Date(rawSched).toISOString().replace(/\.\d{3}Z$/, 'Z') : null;
  const titleTxt = ($('ac-pub-title')?.value || '').trim();
  try {
    await api(`${BASE}/publishing/jobs`, {
      method: 'POST',
      body: {
        clip_id: clipId,
        account_id: accId,
        scheduled_at: schedIso,
        run_qc: Boolean($('ac-pub-qc')?.checked),
        payload: titleTxt ? { title: titleTxt, caption: titleTxt } : {},
      },
    });
    toast(schedIso ? 'Publish terjadwal ditambahkan ke antrean' : 'Job publish ditambahkan ke antrean');
    renderPubJobs();
  } catch (err) {
    toast(err.message || 'Gagal membuat job publish', true);
  }
});

hooks.loadPublishing = loadPublishing;

// ---------- Analytics ----------

export async function loadAnalytics() {
  const cards = $('ac-an-cards');
  const plats = $('ac-an-platforms');
  const camps = $('ac-an-campaigns');
  if (!cards || !plats) return;
  try {
    const [an, usage] = await Promise.all([
      api(`${BASE}/analytics/summary`),
      api(`${BASE}/ai/usage?limit=10`),
    ]);
    const t = an.totals || {};
    const ut = usage.totals || {};
    cards.replaceChildren(
      el('div', { class: 'stat-card' }, el('div', { class: 'stat-lbl' }, 'Total Views'), el('div', { class: 'stat-val' }, String(t.views || 0))),
      el('div', { class: 'stat-card' }, el('div', { class: 'stat-lbl' }, 'Likes / Comments'), el('div', { class: 'stat-val' }, `${t.likes || 0} / ${t.comments || 0}`)),
      el('div', { class: 'stat-card' }, el('div', { class: 'stat-lbl' }, 'Shares'), el('div', { class: 'stat-val' }, String(t.shares || 0))),
      el('div', { class: 'stat-card' }, el('div', { class: 'stat-lbl' }, 'Token AI Terpakai'), el('div', { class: 'stat-val' }, `${ut.total_tokens || 0} ($${Number(ut.estimated_cost_usd || 0).toFixed(4)})`)),
    );

    const pList = an.by_platform || [];
    if (!pList.length) {
      plats.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada data analitik platform.')));
    } else {
      plats.replaceChildren(
        ...pList.map((p) =>
          el(
            'div',
            { class: 'dash-row' },
            el('div', { class: 'grow min0' }, el('div', { class: 'dash-row-title' }, p.platform.toUpperCase()), el('div', { class: 'dash-row-meta' }, `${p.views} views · ${p.likes} likes · ${p.comments} comments · ${p.shares} shares`)),
            el('span', { class: 'badge-pill ok' }, `$${Number(p.estimated_revenue || 0).toFixed(2)}`),
          ),
        ),
      );
    }

    if (camps) {
      const cList = an.by_campaign || [];
      if (!cList.length) {
        camps.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada campaign untuk dianalisis.')));
      } else {
        camps.replaceChildren(
          ...cList.map((c) =>
            el(
              'div',
              { class: 'dash-row' },
              el('div', { class: 'grow min0' }, el('div', { class: 'dash-row-title' }, c.name), el('div', { class: 'dash-row-meta' }, `${c.clips_generated || 0} klip · ${c.views || 0} views · ${c.likes || 0} likes`)),
              el('span', { class: 'badge-pill' }, c.status),
            ),
          ),
        );
      }
    }
  } catch { /* abaikan */ }
}

$('ac-an-sync-yt')?.addEventListener('click', async () => {
  const vid = ($('ac-an-yt-vid')?.value || '').trim();
  if (!vid) return toast('Masukkan YouTube Video ID', true);
  try {
    await api(`${BASE}/analytics/sync-youtube`, { method: 'POST', body: { video_id: vid } });
    toast(`Statistik YouTube (${vid}) berhasil disinkronkan`);
    loadAnalytics();
  } catch (err) {
    toast(err.message || 'Gagal sinkronisasi YouTube API', true);
  }
});

$('ac-an-rec-save')?.addEventListener('click', async () => {
  try {
    await api(`${BASE}/analytics/record`, {
      method: 'POST',
      body: {
        platform: $('ac-an-rec-plat')?.value || 'youtube',
        external_video_id: ($('ac-an-rec-vid')?.value || '').trim(),
        views: Number($('ac-an-rec-views')?.value || 0),
        likes: Number($('ac-an-rec-likes')?.value || 0),
        comments: Number($('ac-an-rec-comments')?.value || 0),
        estimated_revenue: Number($('ac-an-rec-rev')?.value || 0),
      },
    });
    toast('Metrik analitik disimpan');
    loadAnalytics();
  } catch (err) {
    toast(err.message || 'Gagal menyimpan metrik', true);
  }
});

hooks.loadAnalytics = loadAnalytics;

// ---------- Earnings Tracker ----------

export async function loadEarnings() {
  const cards = $('ac-earn-cards');
  const campSel = $('ac-earn-camp');
  const campBox = $('ac-earn-campaigns');
  const listBox = $('ac-earn-list');
  if (!cards) return;

  try {
    const [earn, campsRes] = await Promise.all([
      api(`${BASE}/earnings/summary`),
      api(`${BASE}/campaigns`),
    ]);
    if (campSel) {
      const cur = campSel.value;
      campSel.replaceChildren(el('option', { value: '' }, 'Tanpa Campaign Spesifik'));
      for (const c of campsRes.campaigns || []) {
        campSel.append(el('option', { value: c.id }, c.name));
      }
      if (cur) campSel.value = cur;
    }

    cards.replaceChildren(
      el('div', { class: 'stat-card' }, el('div', { class: 'stat-lbl' }, 'Total Pendapatan ($)'), el('div', { class: 'stat-val' }, `$${Number(earn.total_revenue_usd || 0).toFixed(2)}`)),
      el('div', { class: 'stat-card' }, el('div', { class: 'stat-lbl' }, 'Ads / Affiliate ($)'), el('div', { class: 'stat-val' }, `$${Number(earn.analytics_revenue_usd || 0).toFixed(2)} / $${Number(earn.entries_revenue_usd || 0).toFixed(2)}`)),
      el('div', { class: 'stat-card' }, el('div', { class: 'stat-lbl' }, 'Total Biaya AI ($)'), el('div', { class: 'stat-val' }, `$${Number(earn.total_ai_cost_usd || 0).toFixed(4)}`)),
      el('div', { class: 'stat-card' }, el('div', { class: 'stat-lbl' }, 'Margin Bersih / Profit ($)'), el('div', { class: 'stat-val' }, `$${Number(earn.net_margin_usd || 0).toFixed(2)}`)),
    );

    if (campBox) {
      const bc = earn.by_campaign || [];
      if (!bc.length) {
        campBox.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada data ROI campaign.')));
      } else {
        campBox.replaceChildren(
          ...bc.map((c) =>
            el(
              'div',
              { class: 'dash-row' },
              el('div', { class: 'grow min0' }, el('div', { class: 'dash-row-title' }, c.name), el('div', { class: 'dash-row-meta' }, `Pendapatan: $${Number(c.direct_revenue_usd || 0).toFixed(2)} · Biaya AI: $${Number(c.ai_cost_usd || 0).toFixed(4)}`)),
              el('span', { class: Number(c.roi_net_usd) >= 0 ? 'badge-pill ok' : 'badge-pill bad' }, `Net $${Number(c.roi_net_usd || 0).toFixed(2)}`),
            ),
          ),
        );
      }
    }

    if (listBox) {
      const entries = earn.entries || [];
      if (!entries.length) {
        listBox.replaceChildren(el('div', { class: 'empty-state' }, el('p', {}, 'Belum ada catatan pendapatan manual/affiliate.')));
      } else {
        listBox.replaceChildren(
          ...entries.map((e) =>
            el(
              'div',
              { class: 'dash-row' },
              el('div', { class: 'grow min0' }, el('div', { class: 'dash-row-title' }, `$${Number(e.amount_usd).toFixed(2)} · ${e.source_type} (${e.platform.toUpperCase()})`), el('div', { class: 'dash-row-meta' }, `${e.campaign_name ? e.campaign_name + ' · ' : ''}${e.note || e.earned_at}`)),
              el(
                'button',
                {
                  class: 'ghost sm',
                  type: 'button',
                  onclick: async () => {
                    if (!window.confirm('Hapus catatan pendapatan ini?')) return;
                    await api(`${BASE}/earnings/entries/${e.id}`, { method: 'DELETE' });
                    toast('Catatan pendapatan dihapus');
                    loadEarnings();
                  },
                },
                'Hapus',
              ),
            ),
          ),
        );
      }
    }
  } catch { /* abaikan */ }
}

$('ac-earn-add')?.addEventListener('click', async () => {
  const amt = Number($('ac-earn-amt')?.value || 0);
  if (amt <= 0) return toast('Masukkan jumlah pendapatan lebih dari 0', true);
  try {
    await api(`${BASE}/earnings/entries`, {
      method: 'POST',
      body: {
        platform: $('ac-earn-plat')?.value || 'youtube',
        source_type: $('ac-earn-type')?.value || 'ad_revenue',
        campaign_id: $('ac-earn-camp')?.value || null,
        amount_usd: amt,
        note: ($('ac-earn-note')?.value || '').trim(),
      },
    });
    if ($('ac-earn-amt')) $('ac-earn-amt').value = '';
    if ($('ac-earn-note')) $('ac-earn-note').value = '';
    toast('Pendapatan berhasil dicatat');
    loadEarnings();
  } catch (err) {
    toast(err.message || 'Gagal mencatat pendapatan', true);
  }
});

hooks.loadEarnings = loadEarnings;

// ---------- Session 1-Click Auto Clipper & Auto Clipper Settings ----------

$('s-autoclipper')?.addEventListener('click', async () => {
  if (!S.current) return toast('Buka proyek video terlebih dahulu', true);
  try {
    const res = await api(`${BASE}/sessions/${S.current}/auto-process`, {
      method: 'POST',
      body: { auto_edit: true, run_qc: true, output_limit: 3 },
    });
    toast('AI Auto Clipper dijalankan di Queue Center!');
    hooks.show?.('queue');
    hooks.loadQueue?.();
    return res;
  } catch (err) {
    toast(err.message || 'Gagal memulai AI Auto Clipper', true);
  }
});

export async function loadAcSettings() {
  try {
    const res = await api(`${BASE}/settings`);
    const s = res.settings || {};
    if ($('ac-set-whisper') && s.whisper_engine) $('ac-set-whisper').value = s.whisper_engine;
    if ($('ac-set-autoedit')) $('ac-set-autoedit').checked = s.auto_edit_on_run !== false;
    if ($('ac-set-sched')) $('ac-set-sched').checked = s.scheduler_enabled !== false;
  } catch { /* abaikan */ }
}

$('ac-set-save')?.addEventListener('click', async () => {
  try {
    await api(`${BASE}/settings`, {
      method: 'PUT',
      body: {
        whisper_engine: $('ac-set-whisper')?.value || 'offline',
        auto_edit_on_run: Boolean($('ac-set-autoedit')?.checked),
        scheduler_enabled: Boolean($('ac-set-sched')?.checked),
      },
    });
    toast('Preferensi AI Auto Clipper disimpan');
  } catch (err) {
    toast(err.message || 'Gagal menyimpan preferensi', true);
  }
});

hooks.loadAcSettings = loadAcSettings;
