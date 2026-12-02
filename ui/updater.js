export async function updateOnStartup(setText, showVersion, { Channel, invoke } = window.__TAURI__.core) {
  const onStatus = new Channel();
  let updateFound = false;
  let installed;
  onStatus.onmessage = ([version, state]) => {
    installed = version;
    showVersion(version, state);
    updateFound = ['one', 'multiple', 'available'].includes(state);
    if (updateFound) setText('status', 'Downloading update…');
  };
  try {
    await invoke('update_on_startup', { onStatus });
  } catch (error) {
    console.warn('Startup update:', error);
    if (updateFound) setText('update-error', 'Update failed. Lite will try again on the next launch.');
    else if (installed) showVersion(installed, 'unavailable');
  }
  setText('status', 'Paused');
}
