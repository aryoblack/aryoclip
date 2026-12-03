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
    relaunch: () => invoke('app_relaunch'),
    installUpdate: (p) => invoke('install_update', { path: p }),
    pathForFile: (file) => (typeof file === 'string' ? file : file?.path || file),
  };
  window.aryoclip = bridge;
  window.klipku = bridge;
})();
