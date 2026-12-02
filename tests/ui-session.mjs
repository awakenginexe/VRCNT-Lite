import test from 'node:test';
import assert from 'node:assert/strict';
import { createSession } from '../ui/session.mjs';

test('finals are sent in order and stale translations are discarded', async () => {
  const calls = [], pending = [];
  const session = createSession({
    translate: text => new Promise(resolve => pending.push(() => resolve(text.toUpperCase()))),
    send: async text => { calls.push(text); return text; },
    update: () => {}, now: (() => { let time = 0; return () => time += 2000; })()
  });
  session.resume();
  session.final('one'); session.final('two');
  assert.equal(pending.length, 1);
  pending.shift()(); await new Promise(resolve => setTimeout(resolve, 0));
  assert.deepEqual(calls, ['ONE']);
  assert.equal(pending.length, 1);
  session.invalidate(); pending.shift()(); await new Promise(resolve => setTimeout(resolve, 0));
  assert.deepEqual(calls, ['ONE']);
});

test('each phrase reports translating, then sent, then idle once nothing is left', async () => {
  const updates = [];
  const session = createSession({
    translate: async text => text.toUpperCase(),
    send: async text => text,
    update: (state, value) => updates.push([state, value]),
    now: (() => { let time = 0; return () => time += 2000; })()
  });
  session.resume();
  session.final('hello');
  session.final('how are you');
  for (let i = 0; i < 10; i++) await new Promise(resolve => setTimeout(resolve, 0));
  assert.deepEqual(updates.map(([state]) => state), ['translating', 'sending', 'sent', 'translating', 'sending', 'sent', 'idle']);
  assert.deepEqual(updates.filter(([state]) => state === 'translating').map(([, text]) => text), ['hello', 'how are you']);
});

test('a phrase dropped by a language change still ends idle', async () => {
  let resolve; const updates = [];
  const session = createSession({ translate: () => new Promise(r => { resolve = r; }), send: async t => t, update: state => updates.push(state) });
  session.resume(); session.final('hello'); session.invalidate(); resolve('HELLO');
  await new Promise(r => setTimeout(r, 0));
  assert.deepEqual(updates, ['translating', 'idle']);
});

test('pause drops queued results and translation errors never send', async () => {
  let resolve; const sent = [], updates = [];
  const session = createSession({ translate: () => new Promise(r => { resolve = r; }), send: async t => sent.push(t), update: (...x) => updates.push(x) });
  session.resume(); session.final('hello'); session.pause(); resolve('HELLO');
  await new Promise(r => setTimeout(r, 0));
  assert.deepEqual(sent, []);
  const failed = createSession({ translate: async () => { throw Error('offline'); }, send: async t => sent.push(t), update: (...x) => updates.push(x) });
  failed.resume(); failed.final('hello'); await new Promise(r => setTimeout(r, 0));
  assert.deepEqual(sent, []); assert.ok(updates.some(x => x[0] === 'error'));
});

test('dispatches are paced across pause and stale waits are cancelled', async () => {
  let time = 0;
  const sent = [], waits = [];
  const session = createSession({
    translate: async text => text.toUpperCase(),
    send: async text => { sent.push(text); return text; },
    update: () => {}, now: () => time,
    wait: (ms, signal) => new Promise(resolve => {
      const item = { ms, release: resolve }; waits.push(item);
      signal.addEventListener('abort', resolve, { once: true });
    })
  });
  session.resume(); session.final('first');
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.deepEqual(sent, ['FIRST']);
  session.final('second'); await new Promise(resolve => setTimeout(resolve, 0));
  assert.equal(waits[0].ms, 1500);
  session.pause(); session.resume(); session.final('third');
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.deepEqual(sent, ['FIRST']);
  assert.equal(waits[1].ms, 1500);
  time = 1500; waits[1].release();
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.deepEqual(sent, ['FIRST', 'THIRD']);
});


test('provider failure stops the session and drops queued speech', async () => {
  let reject;
  const translated = [], updates = [];
  const session = createSession({
    translate: text => { translated.push(text); return new Promise((_, fail) => { reject = fail; }); },
    send: async text => text,
    update: (...args) => updates.push(args)
  });
  session.resume();
  session.final('first');
  session.final('queued');
  reject(Error('rate limited'));
  await new Promise(resolve => setTimeout(resolve, 0));
  session.final('later');
  assert.deepEqual(translated, ['first']);
  assert.ok(updates.some(([state, text]) => state === 'error' && text === 'rate limited'));
});

test('a full queue is nonfatal and reports a separate state', async () => {
  let resolve;
  const updates = [];
  const session = createSession({
    translate: () => new Promise(done => { resolve = done; }),
    send: async text => text,
    update: (...args) => updates.push(args)
  });
  session.resume();
  for (const text of ['one', 'two', 'three', 'four', 'five']) session.final(text);
  assert.ok(updates.some(([state]) => state === 'busy'));
  assert.ok(!updates.some(([state]) => state === 'error'));
  session.pause();
  resolve('one');
});

test('OSC send failure also stops queued speech', async () => {
  const translated = [], updates = [];
  const session = createSession({
    translate: async text => { translated.push(text); return text; },
    send: async () => { throw Error('OSC unavailable'); },
    update: (...args) => updates.push(args)
  });
  session.resume();
  session.final('first');
  session.final('queued');
  await new Promise(resolve => setTimeout(resolve, 0));
  session.final('later');
  assert.deepEqual(translated, ['first']);
  assert.ok(updates.some(([state, text]) => state === 'error' && text === 'OSC unavailable'));
});
