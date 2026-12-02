import assert from 'node:assert/strict';
import test from 'node:test';
import { updateOnStartup } from '../ui/updater.js';

test('startup continues after a check and reports a failed download only when a new release was found', async t => {
  t.mock.method(console, 'warn', () => {});
  for (const result of ['current', 'offline', 'bad signature']) {
    const messages = [];
    await updateOnStartup((...message) => messages.push(message), {
      Channel: class {},
      async invoke(command, { onDownload }) {
        assert.equal(command, 'update_on_startup');
        if (result === 'bad signature') onDownload.onmessage();
        if (result !== 'current') throw Error(result);
      }
    });
    assert.deepEqual(messages, [
      ...(result === 'bad signature' ? [
        ['status', 'Downloading update…'],
        ['update-error', 'Update failed. Lite will try again on the next launch.']
      ] : []),
      ['status', 'Paused']
    ]);
  }
});
