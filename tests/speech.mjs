import assert from 'node:assert/strict';
import test from 'node:test';
import { startSpeech } from '../ui/speech.js';
import { sourceLanguages, targetLanguages } from '../ui/languages.js';

test('Thai and Chinese map to the appropriate text languages', () => {
  const sources = new Map(sourceLanguages.map(row => [row.code, row.translationCode]));
  assert.equal(sources.get('th-TH') || sources.get('th'), 'th');
  assert.ok(targetLanguages.some(row => row.code === 'zh-TW'));
  assert.ok(targetLanguages.some(row => row.code === 'th' && row.label.includes('ไทย')));
  assert.equal(new Set(targetLanguages.map(x => x.code)).size, targetLanguages.length);
  assert.ok(sourceLanguages.every(s => s.label && targetLanguages.some(t => t.code === s.translationCode)));
  assert.equal(sources.get('zh-CN'), 'zh-CN');
  assert.equal(sources.get('zh-TW'), 'zh-TW');
  assert.equal(sources.get('pt-PT'), 'pt');
  assert.equal(sources.get('nb-NO'), 'no');
  assert.equal(sourceLanguages.length, 126, 'every Edge speech locale VRCNT verified');
});

const tick = () => new Promise(resolve => setImmediate(resolve));
const idle = new Promise(() => {});

test('Bing starts with the selected language and only finals go to translation', async () => {
  const calls = [], events = [];
  async function invoke(command, args) {
    calls.push([command, args]);
    if (command === 'read_bing') return [
      {kind:'ready', text:''}, {kind:'partial', text:'สวัส'}, {kind:'final', text:'สวัสดี'}
    ];
  }
  const handle = startSpeech({ locale: 'th-TH', microphone: 'Headset Microphone' }, {
    onReady: () => events.push('ready'), onPartial: text => events.push('partial ' + text),
    onFinal: text => events.push('final ' + text), onError: assert.fail
  }, invoke, () => idle);
  await tick();
  handle.stop();
  await tick();
  assert.deepEqual(calls.map(([name]) => name), ['open_bing','read_bing','close_bing']);
  assert.equal(calls[0][1].locale, 'th-TH');
  assert.equal(calls[0][1].microphone, 'Headset Microphone');  assert.deepEqual(events, ['ready','partial สวัส','final สวัสดี']);
});

test('pausing waits for microphone teardown and drops an in-flight late phrase', async () => {
  let finishRead;
  const calls = [], events = [];
  const invoke = async (command) => {
    calls.push(command);
    if (command === 'read_bing') return new Promise(resolve => { finishRead = resolve; });
  };
  const handle = startSpeech({ locale: 'en-US' }, {
    onReady() {}, onPartial() {}, onFinal: text => events.push(text), onError: assert.fail
  }, invoke);
  await tick();
  handle.stop();
  finishRead([{kind:'final',text:'stale'}]);
  await tick();
  assert.deepEqual(calls, ['open_bing','read_bing','close_bing']);
  assert.deepEqual(events, []);
});
