// Bridge native Tauri v2 (WebView2) agar UI AryoClip berjalan identik dengan Electron.
(function initTauriBridge() {
  if (typeof window === 'undefined' || window.aryoclip || !window.__TAURI__) return;
  const invoke = window.__TAURI__.core.invoke;
  const bridge = {
    backendInfo: () => invoke('backend_info'),
    backendLog: () => invoke('backend_log'),
    openPath: (p) => invoke('open_path', { path: p }),
    showItem: (p) => invoke('show_item', { path: p }),
    openExternal: (url) => invoke('open_external', { url }),
    pickVideo: () => invoke('pick_video'),
    pickFolder: () => invoke('pick_folder'),
    pickImage: () => invoke('pick_image'),
    pickAudio: () => invoke('pick_audio'),
    mediaKeyStatus: () => invoke('settings_get_media_api_status'),
    saveMediaKey: (provider, apiKey) =>
      invoke('settings_save_media_api_key', { provider, apiKey }),
    relaunch: () => invoke('app_relaunch'),
    installUpdate: (p) => invoke('install_update', { path: p }),
    pathForFile: (file) => (typeof file === 'string' ? file : file?.path || file),
    publisher: {
      overview: () => invoke('pub_overview'),
      listAccounts: () => invoke('pub_list_accounts'),
      disconnectAccount: (accountId) => invoke('pub_disconnect_account', { accountId }),
      getOAuthConfig: (platform) => invoke('pub_get_oauth_config', { platform }),
      saveOAuthCredentials: (platform, clientId, clientSecret) =>
        invoke('pub_save_oauth_credentials', { platform, clientId, clientSecret }),
      startOAuth: (platform) => invoke('pub_start_oauth', { platform }),
      fetchTiktokCreatorInfo: (accountId) => invoke('pub_fetch_tiktok_creator_info', { accountId }),
      createJob: (input) => invoke('pub_create_job', { input }),
      listJobs: (limit) => invoke('pub_list_jobs', { limit }),
      targetAction: (targetId, action) => invoke('pub_target_action', { targetId, action }),
      listLogs: (jobId, targetId, limit) => invoke('pub_list_logs', { jobId, targetId, limit }),
      getSettings: () => invoke('pub_get_settings'),
      updateSetting: (key, value) => invoke('pub_update_setting', { key, value }),
      serviceStatus: () => invoke('pub_service_status'),
      startService: () => invoke('pub_start_service'),
      stopService: () => invoke('pub_stop_service'),
      facebookPersonalCapability: () => invoke('pub_facebook_personal_capability'),
    },
    pickSaveThumbnail: (defaultName, format) =>
      invoke('pick_save_thumbnail', { defaultName, format }),
    thumbnail: {
      listPresets: () => invoke('thumb_list_presets'),
      listFonts: () => invoke('thumb_list_fonts'),
      listClips: (limit) => invoke('thumb_list_clips', { limit }),
      getClipContext: (videoId) => invoke('thumb_get_clip_context', { videoId }),
      startGenerate: (req) => invoke('thumb_start_generate', { req }),
      getProgress: () => invoke('thumb_get_progress'),
      cancelGenerate: () => invoke('thumb_cancel_generate'),
      listProjects: (limit) => invoke('thumb_list_projects', { limit }),
      getProject: (projectId) => invoke('thumb_get_project', { projectId }),
      getLatestForVideo: (videoId) => invoke('thumb_get_latest_for_video', { videoId }),
      renameProject: (projectId, title) => invoke('thumb_rename_project', { projectId, title }),
      renderPreview: (config, previewWidth) =>
        invoke('thumb_render_preview', { config, previewWidth }),
      saveVariation: (variationId, config, selectVariation = true, syncToClip = true) =>
        invoke('thumb_save_variation', { variationId, config, selectVariation, syncToClip }),
      selectVariation: (variationId) => invoke('thumb_select_variation', { variationId }),
      addAsset: (projectId, assetType, filePath) =>
        invoke('thumb_add_asset', { projectId, assetType, filePath }),
      extractFrame: (projectId, timestampS) =>
        invoke('thumb_extract_frame', { projectId, timestampS }),
      generateHeadlines: (videoId, niche, hint) =>
        invoke('thumb_generate_headlines', { videoId, niche, hint }),
      listTemplates: (niche) => invoke('thumb_list_templates', { niche }),
      saveTemplate: (name, niche, config) =>
        invoke('thumb_save_template', { name, niche, config }),
      exportThumbnail: (opts) => invoke('thumb_export', { opts }),
    },
    quote: {
      dashboard: () => invoke('quote_dashboard'),
      createProject: (input) => invoke('quote_create_project', { input }),
      listProjects: (limit) => invoke('quote_list_projects', { limit }),
      getProject: (projectId) => invoke('quote_get_project', { projectId }),
      deleteProject: (projectId) => invoke('quote_delete_project', { projectId }),
      generateQuotes: (projectId, count) => invoke('quote_generate_quotes', { projectId, count }),
      updateItem: (item) => invoke('quote_update_item', { item }),
      selectItem: (projectId, itemId) => invoke('quote_select_item', { projectId, itemId }),
      regenerateStoryboard: (projectId) => invoke('quote_regenerate_storyboard', { projectId }),
      updateScene: (scene) => invoke('quote_update_scene', { scene }),
      startRender: (projectId) => invoke('quote_start_render', { projectId }),
      startBatch: (input) => invoke('quote_start_batch', { input }),
      listJobs: (limit) => invoke('quote_list_jobs', { limit }),
      cancelJob: (jobId) => invoke('quote_cancel_job', { jobId }),
      retryJob: (jobId) => invoke('quote_retry_job', { jobId }),
      listJobLogs: (jobId) => invoke('quote_list_job_logs', { jobId }),
      listTemplates: (category) => invoke('quote_list_templates', { category }),
      createTemplate: (template) => invoke('quote_create_template', { template }),
      updateTemplate: (template) => invoke('quote_update_template', { template }),
      duplicateTemplate: (id, newName) => invoke('quote_duplicate_template', { id, newName }),
      deleteTemplate: (id) => invoke('quote_delete_template', { id }),
      listAssets: (filter) => invoke('quote_list_assets', { filter }),
      importVisual: (filePath, category, licenseInfo) =>
        invoke('quote_import_visual', { filePath, category, licenseInfo }),
      generateNicheVideo: (niche, visualStyle, videoRatio, durationS) =>
        invoke('quote_generate_niche_video', { niche, visualStyle, videoRatio, durationS }),
      importMusic: (filePath, category, licenseInfo) =>
        invoke('quote_import_music', { filePath, category, licenseInfo }),
      deleteAsset: (id) => invoke('quote_delete_asset', { id }),
      saveStockKey: (provider, apiKey) => invoke('quote_save_stock_key', { provider, apiKey }),
      listVoiceProfiles: () => invoke('quote_list_voice_profiles'),
      createVoiceProfile: (profile) => invoke('quote_create_voice_profile', { profile }),
      deleteVoiceProfile: (id) => invoke('quote_delete_voice_profile', { id }),
      previewVoice: (text, voicePreset, speed, pitch) =>
        invoke('quote_preview_voice', { text, voicePreset, speed, pitch }),
      listHistory: (limit) => invoke('quote_list_history', { limit }),
      readMediaBytes: (filePath) => invoke('quote_read_media_bytes', { filePath }),
    },
    backgroundGenerator: {
      generate: (req) => invoke('bg_generate', { req }),
      getProgress: () => invoke('bg_get_progress'),
      cancel: () => invoke('bg_cancel'),
      searchStock: (query, provider, aspectRatio, minDurationS) =>
        invoke('bg_search_stock', { query, provider, aspectRatio, minDurationS }),
      downloadStock: (item, bgProjectId) => invoke('bg_download_stock', { item, bgProjectId }),
      listProjects: (limit) => invoke('bg_list_projects', { limit }),
      getProject: (projectId) => invoke('bg_get_project', { projectId }),
      listAssets: (limit) => invoke('bg_list_assets', { limit }),
      deleteAsset: (assetId) => invoke('bg_delete_asset', { assetId }),
      listJobs: (limit) => invoke('bg_list_jobs', { limit }),
      listPresets: () => invoke('bg_list_presets'),
      createPreset: (name, category, promptTemplate, settings) =>
        invoke('bg_create_preset', { name, category, promptTemplate, settings }),
      listProviders: () => invoke('bg_list_providers'),
      updateProvider: (providerName, enabled, configuration) =>
        invoke('bg_update_provider', { providerName, enabled, configuration }),
      saveProviderKey: (providerName, apiKey) =>
        invoke('bg_save_provider_key', { providerName, apiKey }),
      attachToQuote: (assetId, quoteProjectId) =>
        invoke('bg_attach_to_quote', { assetId, quoteProjectId }),
    },
  };
  window.aryoclip = bridge;
  window.klipku = bridge;
})();
