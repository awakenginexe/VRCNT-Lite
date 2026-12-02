const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
let nextSession = 0;
let transition = Promise.resolve();

export function startSpeech({ locale, microphone = null }, handlers, invoke = window.__TAURI__.core.invoke, sleep = wait) {
  const session = ++nextSession;
  let stopped = false;
  let ready = false;
  const opening = transition.then(() => {
    if (!stopped) return invoke('open_bing', { session, locale, microphone });
  });
  transition = opening.catch(() => {});

  function stop() {
    if (stopped) return;
    stopped = true;
    transition = opening.catch(() => {}).then(() => invoke('close_bing', { session })).catch(() => {});
  }

  async function listen() {
    try {
      await opening;
      const deadline = Date.now() + 35000;
      while (!stopped) {
        const events = await invoke('read_bing', { session });
        if (stopped) return;
        for (const {kind, text} of events || []) {
          if (stopped) return;
          switch (kind) {
            case 'ready': ready = true; handlers.onReady(); break;
            case 'partial': handlers.onPartial(text); break;
            case 'final': if (text.trim()) handlers.onFinal(text); break;
            case 'error': throw new Error(text);
          }
        }
        if (!ready && Date.now() > deadline) throw new Error('Bing speech could not start. Check your connection and Windows microphone access, then try again.');
        await sleep(250);
      }
    } catch (error) {
      if (!stopped) {
        stop();
        handlers.onError(String(error?.message || error));
      }
    }
  }
  listen();
  return { stop };
}
