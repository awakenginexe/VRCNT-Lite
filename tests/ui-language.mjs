import assert from 'node:assert/strict';
import test from 'node:test';
import { resolveUiLanguage, translateUi, localizeError } from '../ui/i18n.js';
import { localizeLanguages, sourceLanguages, targetLanguages } from '../ui/languages.js';
import { searchLanguages } from '../ui/picker.js';

const settingsLabels = { en: 'Settings', th: 'การตั้งค่า', 'zh-Hans': '设置', 'zh-Hant': '設定', ja: '設定', ko: '설정' };

test('every catalog covers the same messages and preserves their placeholders', async () => {
  const { default: reference } = await import('../ui/locales/th.js');
  const markers = text => (text.match(/\{\w+\}/g) ?? []).sort();
  for (const locale of Object.keys(settingsLabels).filter(code => code !== 'en')) {
    const { default: catalog } = await import(`../ui/locales/${locale}.js`);
    assert.deepEqual(Object.keys(catalog).sort(), Object.keys(reference).sort(), locale);
    for (const [key, value] of Object.entries(catalog)) {
      assert.ok(value.trim(), `${locale}: ${key}`);
      assert.deepEqual(markers(value), markers(key), `${locale}: ${key}`);
    }
  }
});

test('saved UI language wins, then supported system preferences, then English', () => {
  for (const [saved, preferred, expected] of [
    ['ja', ['th-TH'], 'ja'], [undefined, ['fr-FR', 'th-TH'], 'th'], ['unknown', ['ko-KR'], 'ko'],
    [null, ['zh', 'ja'], 'zh-Hans'], [null, ['zh-SG'], 'zh-Hans'], [null, ['zh-TW'], 'zh-Hant'],
    [null, ['zh-HK'], 'zh-Hant'], [null, ['zh-MO'], 'zh-Hant'], [null, ['zh-Hans-TW'], 'zh-Hans'],
    [null, ['zh-Hant-CN'], 'zh-Hant'], [null, ['invalid!', 'de-DE'], 'en']
  ]) assert.equal(resolveUiLanguage(saved, preferred), expected);
});

test('each interface translates settings and native errors while preserving diagnostic details', () => {
  for (const [locale, label] of Object.entries(settingsLabels)) {
    assert.equal(translateUi(locale, 'Settings'), label);
    const name = 'Headset {detail} $&';
    const error = `Microphone "${name}" is not connected. Choose another microphone.`;
    const localized = localizeError(locale, error);
    assert.ok(localized.includes(name), locale);
    if (locale !== 'en') {
      assert.notEqual(localized, error, locale);
      assert.notEqual(localizeError(locale, 'Invalid Gemini model ID'), 'Invalid Gemini model ID', locale);
    }
    assert.equal(localizeError(locale, 'Driver status 0x80070005'), 'Driver status 0x80070005');
  }
});

test('localizing a picker changes display names and preserves every speech and translation code', () => {
  for (const locale of Object.keys(settingsLabels)) {
    for (const list of [sourceLanguages, targetLanguages]) {
      const localized = localizeLanguages(list, locale);
      const codes = rows => rows.map(({ code, translationCode }) => [code, translationCode]).sort();
      assert.deepEqual(codes(localized), codes(list));
    }
  }
  const japanese = localizeLanguages(targetLanguages, 'ja');
  assert.equal(searchLanguages(japanese, 'タイ語')[0].code, 'th');
  assert.equal(searchLanguages(japanese, 'Thai')[0].code, 'th');
  assert.equal(searchLanguages(japanese, 'ไทย')[0].code, 'th');
  assert.match(japanese.find(row => row.code === 'zh-CN').label, /簡体/);
  assert.match(japanese.find(row => row.code === 'zh-TW').label, /繁体/);
});
