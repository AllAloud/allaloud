const { app, BrowserWindow, session } = require('electron');
app.commandLine.appendSwitch('force-renderer-accessibility');
app.disableHardwareAcceleration();
app.whenReady().then(() => {
  app.setAccessibilitySupportEnabled(true);
  session.defaultSession.webRequest.onBeforeRequest({urls:['http://*/*','https://*/*']}, (_, done) => done({cancel:true}));
  const win = new BrowserWindow({title:'AllAloud Electron CI', width:720,height:540,
    webPreferences:{nodeIntegration:false,contextIsolation:true,sandbox:true}});
  win.loadFile('index.html', {query:{fixture:'electron'}}).catch(e => { console.error(e); app.exit(1); });
});
app.on('window-all-closed', () => app.quit());
