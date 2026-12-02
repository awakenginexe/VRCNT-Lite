import { speechLocales, textLanguages } from './language-data.js';
import { translateUi } from './i18n.js';

const targetCodes = new Set(textLanguages.map(([code]) => code));
const englishNames = new Intl.DisplayNames(['en'], { type: 'language' });
// Google needs the base language for the text it receives; Chinese and a few others use their own codes.
const preferredSource = {
  'zh-CN': ['zh-CN'], 'zh-TW': ['zh-TW'], 'zh-HK': ['yue', 'zh-TW'],
  'nb-NO': ['no'], 'fil-PH': ['tl', 'fil'], 'he-IL': ['he', 'iw']
};
const labelOverrides = { 'zh-HK': 'Cantonese (Hong Kong)' };

function labelWithNativeName(code, label) {
  try {
    const name = new Intl.DisplayNames([code], { type: 'language', fallback: 'none' }).of(code);
    if (name && /[^\u0000-\u007f]/u.test(name) && !label.includes(name)) return `${label} · ${name}`;
  } catch {
    // Some speech-specific dialect tags are outside the browser's locale registry.
  }
  return label;
}

export function translationCode(locale) {
  const language = locale.split('-')[0];
  return [...(preferredSource[locale] ?? []), language, locale].find(code => targetCodes.has(code)) ?? 'auto';
}

export const targetLanguages = textLanguages.map(([code, label]) => ({
  code, label: labelWithNativeName(code, label)
}));

export const sourceLanguages = speechLocales.map(code => ({
  code,
  label: labelWithNativeName(code, labelOverrides[code] ?? englishNames.of(code)),
  translationCode: translationCode(code)
})).sort((a, b) => a.label.localeCompare(b.label, 'en'));

export function localizeLanguages(languages, locale) {
  if (locale === 'en') return languages;
  const names = new Intl.DisplayNames(locale, { type: 'language', fallback: 'none' });
  const collator = new Intl.Collator(locale);
  const displayCodes = { 'zh-CN': 'zh-Hans', 'zh-TW': 'zh-Hant' };
  return languages.map(language => {
    const { code, label } = language;
    const english = label.split(' · ')[0];
    const displayCode = language.translationCode
      ? (code === 'zh-HK' ? 'yue-HK' : code)
      : (displayCodes[code] ?? code);
    const name = names.of(displayCode);
    const localized = name && name !== english ? name : translateUi(locale, english);
    return { ...language, label: labelWithNativeName(displayCode, localized), englishLabel: label };
  }).sort((a, b) => collator.compare(a.label, b.label));
}
