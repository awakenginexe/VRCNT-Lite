function delay(ms, signal) {
  return new Promise(resolve => {
    const timer = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => {
      clearTimeout(timer);
      resolve();
    }, { once: true });
  });
}

export function createSession({ translate, send, update, now = () => performance.now(), wait = delay }) {
  let active = false;
  let generation = 0;
  let running = false;
  let queue = [];
  let lastDispatch = null;
  let waiting = null;

  function invalidate() {
    generation++;
    queue = [];
    waiting?.abort();
  }

  async function drain() {
    if (running || !queue.length) return;
    running = true;
    const { text, version } = queue.shift();
    const current = () => active && version === generation;
    try {
      update('translating', text);
      const translated = await translate(text);
      if (!current()) return;
      const remaining = lastDispatch === null ? 0 : Math.max(0, 1500 - (now() - lastDispatch));
      if (remaining) {
        waiting = new AbortController();
        await wait(remaining, waiting.signal);
        waiting = null;
      }
      if (!current()) return;
      update('sending', translated, text);
      lastDispatch = now();
      const sent = await send(translated, text);
      if (current()) update('sent', sent);
    } catch (error) {
      if (current()) {
        active = false;
        invalidate();
        update('error', String(error?.message || error));
      }
    } finally {
      running = false;
      if (queue.length) drain();
      else update('idle');
    }
  }

  return {
    resume() { active = true; },
    pause() { active = false; invalidate(); },
    invalidate,
    final(text) {
      if (!active || !text.trim()) return;
      if (queue.length >= 3) {
        update('busy', 'Translation is busy. This phrase was skipped.');
        return;
      }
      queue.push({ text, version: generation });
      drain();
    }
  };
}



