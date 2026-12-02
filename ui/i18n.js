import th from './locales/th.js';
import zhHans from './locales/zh-Hans.js';
import zhHant from './locales/zh-Hant.js';
import ja from './locales/ja.js';
import ko from './locales/ko.js';

const catalogs = { en: {}, th, 'zh-Hans': zhHans, 'zh-Hant': zhHant, ja, ko };

export function resolveUiLanguage(saved, preferred) {
  if (Object.hasOwn(catalogs, saved)) return saved;
  for (const tag of preferred) {
    try {
      const locale = new Intl.Locale(tag);
      const code = locale.language === 'zh' ? `zh-${locale.maximize().script}` : locale.language;
      if (Object.hasOwn(catalogs, code)) return code;
    } catch {
      // A malformed system preference can be skipped in favor of the next one.
    }
  }
  return 'en';
}

export function translateUi(locale, message, values) {
  const catalog = catalogs[locale];
  const text = catalog && Object.hasOwn(catalog, message) ? catalog[message] : message;
  if (!values) return text;
  return text.replace(/\{(\w+)\}/g, (placeholder, key) => Object.hasOwn(values, key) ? values[key] : placeholder);
}

// Native commands also return driver and service diagnostics. Translate the app's wording around them.
const connectionError = 'Bing speech could not connect. Check your internet connection. ({detail})';
const nativeTemplates = [
  connectionError,
  'Microsoft speech refused the connection: {detail}',
  'Windows could not list microphones: {detail}',
  'Microphone "{detail}" is not connected. Choose another microphone.',
  'The microphone could not be opened: {detail}',
  'The microphone could not start: {detail}',
  'The microphone uses an unsupported sample format ({detail}).',
  'Could not send to VRChat: {detail}'
];

export function localizeError(locale, error) {
  const message = String(error?.message ?? error);
  for (const template of nativeTemplates) {
    const [start, end] = template.split('{detail}');
    if (message.startsWith(start) && message.endsWith(end)) {
      const detail = message.slice(start.length, message.length - end.length);
      return translateUi(locale, template, { detail: template === connectionError ? localizeError(locale, detail) : detail });
    }
  }
  return translateUi(locale, message);
}
