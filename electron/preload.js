const { contextBridge, ipcRenderer, webUtils } = require('electron');

const bridge = {
  backendInfo: () => ipcRenderer.invoke('backend:info'),
  backendLog: () => ipcRenderer.invoke('backend:log'),
  openPath: (p) => ipcRenderer.invoke('shell:openPath', p),
  showItem: (p) => ipcRenderer.invoke('shell:showItem', p),
  openExternal: (url) => ipcRenderer.invoke('shell:openExternal', url),
  pickVideo: () => ipcRenderer.invoke('dialog:pickVideo'),
  pickFolder: () => ipcRenderer.invoke('dialog:pickFolder'),
  pickImage: () => ipcRenderer.invoke('dialog:pickImage'),
  pickAudio: () => ipcRenderer.invoke('dialog:pickAudio'),
  relaunch: () => ipcRenderer.invoke('app:relaunch'),
  installUpdate: (p) => ipcRenderer.invoke('app:installUpdate', p),
  pathForFile: (file) => webUtils.getPathForFile(file),
};

contextBridge.exposeInMainWorld('aryoclip', bridge);
contextBridge.exposeInMainWorld('klipku', bridge);
