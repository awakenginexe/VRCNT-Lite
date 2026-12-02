import assert from 'node:assert/strict';
import test from 'node:test';
import { updateOnStartup } from '../ui/updater.js';

test('the badge keeps the installed version and reports only confirmed update states', async t => {
  t.mock.method(console, 'warn', () => {});
  for (const result of ['current', 'offline', 'unchecked', 'one', 'multiple', 'available']) {
    const messages = [];
    const versions = [];
    const downloading = ['one', 'multiple', 'available'].includes(result);
    await updateOnStartup((...message) => messages.push(message), (...value) => versions.push(value), {
      Channel: class {},
      async invoke(command, { onStatus }) {
        assert.equal(command, 'update_on_startup');
        if (result !== 'unchecked') onStatus.onmessage(['1.0.1', 'checking']);
        if (result === 'offline') throw Error('offline');
        onStatus.onmessage(['1.0.1', result]);
        if (downloading) throw Error('bad signature');
      }
    });
    assert.deepEqual(versions.at(-1), ['1.0.1', result === 'offline' ? 'unavailable' : result]);
    assert.deepEqual(messages, [
      ...(downloading ? [
        ['status', 'Downloading update…'],
        ['update-error', 'Update failed. Lite will try again on the next launch.']
      ] : []),
      ['status', 'Paused']
    ]);
  }
});
