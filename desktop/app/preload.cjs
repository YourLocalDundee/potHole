// What the potHole pages may ask the Windows app for: the phone connection details (Settings
// screen), and start-up status and retry (the loading screen). Nothing else.
const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("potholeDesktop", {
  phoneInfo: () => ipcRenderer.invoke("phone-info"),
});

contextBridge.exposeInMainWorld("potholeLoading", {
  onStatus: (cb) => ipcRenderer.on("status", (_e, s) => cb(s)),
  retry: () => ipcRenderer.invoke("retry"),
  openLogs: () => ipcRenderer.invoke("open-logs"),
  getDocker: () => ipcRenderer.invoke("get-docker"),
});
