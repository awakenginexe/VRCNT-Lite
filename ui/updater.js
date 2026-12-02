export async function updateOnStartup(setText, { Channel, invoke } = window.__TAURI__.core) {
  const onDownload = new Channel();
  let updateFound = false;
  onDownload.onmessage = () => {
    updateFound = true;
    setText('status', 'Downloading update…');
  };
  try {
    await invoke('update_on_startup', { onDownload });
  } catch (error) {
    console.warn('Startup update:', error);
    if (updateFound) setText('update-error', 'Update failed. Lite will try again on the next launch.');
  }
  setText('status', 'Paused');
}
