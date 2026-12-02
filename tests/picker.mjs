import test from 'node:test';
import assert from 'node:assert/strict';
import { flagFor, searchLanguages } from '../ui/picker.js';
import { sourceLanguages, targetLanguages } from '../ui/languages.js';

test('flags follow each language\'s main country, with Chinese by script', () => {
  assert.equal(flagFor('th').flag, '🇹🇭');
  assert.equal(flagFor('en').flag, '🇺🇸');
  assert.equal(flagFor('pt').flag, '🇧🇷');
  assert.equal(flagFor('pt-PT').flag, '🇵🇹');
  assert.equal(flagFor('zh-Hans').flag, '🇨🇳');
  assert.equal(flagFor('zh-CN').flag, '🇨🇳');
  assert.equal(flagFor('zh-Hant').flag, '🇹🇼');
  assert.equal(flagFor('zh-TW').flag, '🇹🇼');
});

test('stateless or disputed languages get a code badge', () => {
  assert.equal(flagFor('eo').badge, 'EO');
  assert.equal(flagFor('ckb').badge, 'CKB');
  assert.equal(flagFor('ca').badge, 'CA');
  assert.equal(flagFor('bo').badge, 'BO');
  assert.equal(flagFor('la').badge, 'LA');
  assert.equal(flagFor('yi').badge, 'YI');
});

test('every listed language gets a flag or a badge', () => {
  for (const { code } of [...sourceLanguages, ...targetLanguages]) {
    const { flag, badge } = flagFor(code);
    assert.ok(flag || badge, code);
  }
});

test('search matches code, English name and native name, best matches first', () => {
  assert.equal(searchLanguages(targetLanguages, 'th')[0].code, 'th');
  assert.equal(searchLanguages(targetLanguages, 'ไทย')[0].code, 'th');
  assert.equal(searchLanguages(targetLanguages, '  JAPAN ')[0].code, 'ja');
  assert.ok(searchLanguages(targetLanguages, 'francais').some(language => language.code === 'fr'));
  assert.deepEqual(searchLanguages(sourceLanguages, 'portug').map(language => language.code).sort(), ['pt-BR', 'pt-PT']);
  assert.equal(searchLanguages(sourceLanguages, 'th')[0].code, 'th-TH');
  assert.deepEqual(searchLanguages(targetLanguages, 'zzzz'), []);
  assert.equal(searchLanguages(targetLanguages, '').length, targetLanguages.length);
});
