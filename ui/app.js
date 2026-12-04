import { localizeLanguages, sourceLanguages, targetLanguages } from './languages.js';
import { localizeError, resolveUiLanguage, translateUi } from './i18n.js';
import { startSpeech } from './speech.js';
import { createSession } from './session.mjs';
import { updateOnStartup } from './updater.js';
import { attachPicker } from './picker.js';

const $ = id => document.getElementById(id);
const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);
const defaults = { consent: false, listening: false, includeOriginal: true, microphone: '' };
let prefs;
try {
  prefs = { ...defaults, ...JSON.parse(localStorage.getItem('vrcnt-lite-prefs') || '{}') };
} catch {
  prefs = { ...defaults };
}
function savePrefs() {
  try { localStorage.setItem('vrcnt-lite-prefs', JSON.stringify(prefs)); } catch {}
}
let savedUiLanguage = resolveUiLanguage(prefs.uiLanguage, navigator.languages?.length ? navigator.languages : [navigator.language]);
let uiLanguage = savedUiLanguage;
const t = (text, values) => translateUi(uiLanguage, text, values);
const labels = new Map([...document.querySelectorAll('[data-i18n]')].map(node => [node, [node.textContent]]));
const attributes = [...document.querySelectorAll('[data-i18n-attrs]')].flatMap(node =>
  node.dataset.i18nAttrs.split(' ').map(attr => [node, attr, node.getAttribute(attr)])
);

function renderText(node, message, error) {
  node.textContent = error === undefined ? t(message) : t(message, { detail: localizeError(uiLanguage, error) });
}
function setText(id, message, error) {
  const node = $(id);
  labels.set(node, [message, error]);
  renderText(node, message, error);
}
const versionMessages = {
  checking: 'Checking for updates…',
  current: 'Up to date',
  one: 'One release behind',
  multiple: 'Two or more releases behind',
  available: 'Update available',
  unavailable: 'Could not check for updates',
  unchecked: 'Updates are not checked in development builds'
};
function showVersion(version, state) {
  $('app-version').dataset.state = state;
  $('version-number').textContent = `v${version}`;
  setText('version-description', versionMessages[state]);
  $('app-version').title = $('version-description').textContent;
}
function renderUiText() {
  document.documentElement.lang = uiLanguage;
  for (const [node, args] of labels) renderText(node, ...args);
  for (const [node, attr, text] of attributes) node.setAttribute(attr, t(text));
  $('app-version').title = $('version-description').textContent;
}
renderUiText();
const locale = navigator.language || 'en';
const sourceDefault = sourceLanguages.find(x => x.code.toLowerCase() === locale.toLowerCase())
  || sourceLanguages.find(x => x.code.split('-')[0].toLowerCase() === locale.split('-')[0].toLowerCase())
  || sourceLanguages.find(x => x.code.startsWith('en')) || sourceLanguages[0];
// Older versions saved Bing Translator codes such as "th"; keep the same language when the exact code is gone.
const savedSource = sourceLanguages.find(x => x.code === prefs.source)
  || sourceLanguages.find(x => prefs.source && x.code.split('-')[0] === prefs.source.split('-')[0]);
const targetCode = targetLanguages.some(x => x.code === prefs.target)
  ? prefs.target : (targetLanguages.find(x => x.code === 'en') || targetLanguages[0]).code;
$('include-original').checked = prefs.includeOriginal !== false;
const refreshSource = attachPicker($('source'), localizeLanguages(sourceLanguages, uiLanguage), t, (savedSource || sourceDefault).code);
const refreshTarget = attachPicker($('target'), localizeLanguages(targetLanguages, uiLanguage), t, targetCode);
const appWindow = window.__TAURI__.window.getCurrentWindow();
$('window-minimize').addEventListener('click', () => appWindow.minimize());
$('window-close').addEventListener('click', () => appWindow.close());
$('disclosure').hidden = !!prefs.consent;

let service = { provider: 'free', geminiModel: '', mymemoryEmail: '', hasGoogleKey: false, hasGeminiKey: false };
let serviceAtOpen = service;
let speech = null;
let speechVersion = 0;
let listening = false;
const session = createSession({
  translate: text => invoke('translate', {
    text,
    source: sourceLanguages.find(x => x.code === $('source').value).translationCode,
    target: $('target').value
  }),
  send: (translation, original) => invoke('send_chatbox', {
    translation, original, includeOriginal: $('include-original').checked
  }),
  update: (state, value) => {
    if (state === 'idle') {
      inFlight = false;
      dropPending();
      syncTyping();
      return;
    }
    if (state === 'error') {
      pause();
      setText('message', 'Listening stopped. {detail}', value);
      return;
    }
    if (state === 'busy') {
      setText('message', value);
      return;
    }
    setText('status', {
      translating: 'Translating', sending: 'Sending', sent: 'Sent to VRChat'
    }[state]);
    if (state === 'translating') {
      archiveShown();
      inFlight = true;
      syncTyping();
      showPreview(value, '', 'pending');
    }
    if (state === 'sent') {
      // `value` is exactly what VRChat received, including the original line when it fit.
      const lineBreak = value.indexOf('\n');
      shown = { translation: lineBreak < 0 ? value : value.slice(0, lineBreak), original: lineBreak < 0 ? '' : value.slice(lineBreak + 1) };
      showPreview(shown.translation, shown.original, 'sent');
      // A new message may clear VRChat's bubble; if you are already talking again, show it again.
      if (Date.now() < talkingUntil) {
        typingShown = false;
        syncTyping();
      }
    }
    setText('message', '');
  }
});

// The big preview holds the newest message; earlier ones move into the session history above it.
const MAX_HISTORY = 10;
let shown = null;
function showPreview(translation, original, state) {
  // The empty prompt gives way to chat text that must survive interface language changes verbatim.
  labels.delete($('preview-translation'));
  $('preview-translation').textContent = translation;
  $('preview-original').textContent = original;
  $('preview-original').hidden = !original;
  $('preview').classList.remove('empty');
  $('preview').dataset.state = state;
  setText('preview-state', state === 'pending' ? 'Translating…' : '');
  $('stage').scrollTop = $('stage').scrollHeight;
}
function archiveShown() {
  if (!shown) return;
  const item = document.createElement('li');
  const translation = document.createElement('p');
  translation.className = 'history-translation';
  translation.textContent = shown.translation;
  item.append(translation);
  if (shown.original) {
    const original = document.createElement('p');
    original.className = 'history-original';
    original.textContent = shown.original;
    item.append(original);
  }
  $('history').append(item);
  while ($('history').children.length > MAX_HISTORY) $('history').firstElementChild.remove();
  shown = null;
}
function dropPending() {
  if ($('preview').dataset.state === 'pending') {
    $('preview').dataset.state = 'dropped';
    setText('preview-state', 'Not sent');
  }
}

// VRChat's typing bubble shows while you talk and until the translation is sent.
let inFlight = false;
let talkingUntil = 0;
let typingTimer = null;
let typingShown = false;
function syncTyping() {
  const typing = listening && (inFlight || Date.now() < talkingUntil);
  if (typing === typingShown) return;
  typingShown = typing;
  invoke('set_typing', { typing }).catch(() => {});
}
function heardSpeech() {
  talkingUntil = Date.now() + 2500;
  clearTimeout(typingTimer);
  typingTimer = setTimeout(syncTyping, 2600);
  syncTyping();
}

function pause() {
  listening = false;
  document.body.classList.remove('listening');
  speechVersion++;
  session.pause();
  inFlight = false;
  talkingUntil = 0;
  dropPending();
  syncTyping();
  if (speech) { speech.stop(); speech = null; }
  prefs.listening = false;
  savePrefs();
  setText('listen-label', 'Start listening');
  setText('status', 'Paused');
  $('partial').textContent = '';
}
function start() {
  if (listening) return;
  listening = true;
  document.body.classList.add('listening');
  const version = ++speechVersion;
  session.resume();
  setText('listen-label', 'Pause listening');
  setText('status', 'Starting microphone');
  setText('message', '');
  try {
    speech = startSpeech({ locale: $('source').value, microphone: prefs.microphone || null }, {
      onReady: () => {
        if (listening && version === speechVersion) setText('status', 'Listening');
      },
      onPartial: text => {
        if (listening && version === speechVersion) {
          $('partial').textContent = text;
          heardSpeech();
        }
      },
      onFinal: text => {
        if (listening && version === speechVersion) {
          $('partial').textContent = '';
          talkingUntil = 0; // The phrase is complete; translation keeps the bubble up from here.
          session.final(text);
        }
      },
      onError: error => {
        if (listening && version === speechVersion) {
          pause();
          setText('message', '{detail}', error);
          setText('status', 'Needs attention');
        }
      }
    });
    if (listening && version === speechVersion) {
      prefs.listening = true;
      savePrefs();
    } else if (speech) {
      speech.stop();
      speech = null;
    }
  } catch (error) {
    pause();
    setText('status', 'Needs attention');
    setText('message', '{detail}', error);
  }
}
$('listen').addEventListener('click', () => {
  if (listening) { pause(); return; }
  prefs.consent = true;
  $('disclosure').hidden = true;
  savePrefs();
  start();
});
$('source').addEventListener('change', () => {
  prefs.source = $('source').value;
  savePrefs();
  session.invalidate();
  if (listening) { pause(); start(); }
});
$('target').addEventListener('change', () => {
  prefs.target = $('target').value;
  savePrefs();
  session.invalidate();
});
$('include-original').addEventListener('change', () => {
  prefs.includeOriginal = $('include-original').checked;
  savePrefs();
});

const MIC_ICON = '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 2m0 3a3 3 0 0 1 3 -3h0a3 3 0 0 1 3 3v5a3 3 0 0 1 -3 3h0a3 3 0 0 1 -3 -3z"/><path d="M5 10a7 7 0 0 0 14 0"/><path d="M8 21l8 0"/><path d="M12 17l0 4"/></svg>';

const listMicrophones = () => invoke('list_microphones');
function renderMicrophones(names, note, loaded, error) {
  const choices = ['', ...names];
  if (prefs.microphone && !names.includes(prefs.microphone)) choices.push(prefs.microphone);
  $('mic-list').replaceChildren(...choices.map(name => {
    const item = document.createElement('button');
    item.type = 'button';
    item.className = 'mic-option';
    item.setAttribute('role', 'menuitemradio');
    item.setAttribute('aria-checked', String(name === prefs.microphone));
    item.innerHTML = MIC_ICON;
    const label = document.createElement('span');
    label.className = 'name';
    label.textContent = name || t('Windows default');
    item.append(label);
    if (loaded && name && !names.includes(name)) {
      const missing = document.createElement('span');
      missing.className = 'missing';
      missing.textContent = t('Not connected');
      item.append(missing);
    }
    item.addEventListener('click', () => chooseMicrophone(name));
    return item;
  }));
  setText('mic-note', note, error);
  $('mic-note').hidden = !note;
  if ($('mic-panel').matches(':popover-open')) $('mic-list').querySelector('[aria-checked=true]')?.focus();
}
function showMicrophone() {
  const label = t('Choose microphone (current: {name})', { name: prefs.microphone || t('Windows default') });
  $('mic-choose').setAttribute('aria-label', label);
  $('mic-choose').title = label;
}
function chooseMicrophone(name) {
  $('mic-panel').hidePopover();
  $('mic-choose').focus();
  if (name === prefs.microphone) return;
  prefs.microphone = name;
  savePrefs();
  showMicrophone();
  if (listening) { pause(); start(); }
}
$('mic-panel').addEventListener('toggle', async event => {
  $('mic-choose').setAttribute('aria-expanded', String(event.newState === 'open'));
  if (event.newState !== 'open') return;
  renderMicrophones([], 'Looking for microphones…', false);
  try {
    const names = await listMicrophones();
    renderMicrophones(names, names.length ? '' : 'Windows reports no microphones.', true);
  } catch (error) {
    renderMicrophones([], 'Could not read microphone names. {detail}', false, error);
  }
});
$('mic-list').addEventListener('keydown', event => {
  if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
  event.preventDefault();
  const items = [...$('mic-list').children];
  const next = items.indexOf(document.activeElement) + (event.key === 'ArrowDown' ? 1 : -1);
  items[(next + items.length) % items.length]?.focus();
});
showMicrophone();

const oscText = { closed: 'VRChat is not open', off: 'OSC is not connected', on: 'OSC is connected' };
async function updateOscStatus() {
  try {
    const state = await invoke('osc_status');
    if ($('osc-status').dataset.state !== state) {
      $('osc-status').dataset.state = state;
      setText('osc-status', oscText[state]);
    }
  } catch {
    // A failed check keeps the last known status; the next poll tries again.
  }
}
updateOscStatus();
setInterval(updateOscStatus, 2000);

function providerFields() {
  $('mymemory-fields').hidden = $('provider').value !== 'mymemory';
  $('google-fields').hidden = $('provider').value !== 'google';
  $('gemini-fields').hidden = $('provider').value !== 'gemini';
  $('model').required = $('provider').value === 'gemini';
  $('model').setCustomValidity($('model').validity.valueMissing ? t('Enter a Gemini model ID.') : '');
}
function applyUiLanguage(language) {
  if (language === uiLanguage) return;
  uiLanguage = language;
  renderUiText();
  refreshSource(localizeLanguages(sourceLanguages, language));
  refreshTarget(localizeLanguages(targetLanguages, language));
  showMicrophone();
  providerFields();
}
function resetSettings() {
  serviceAtOpen = service;
  $('ui-language').value = savedUiLanguage;
  $('provider').value = service.provider;
  $('model').value = service.geminiModel;
  $('mymemory-email').value = service.mymemoryEmail;
  $('google-key').value = '';
  $('gemini-key').value = '';
  $('remove-google').checked = false;
  $('remove-gemini').checked = false;
  setText('google-key-state', service.hasGoogleKey ? 'A key is saved. Leave blank to keep it.' : 'No key saved.');
  setText('gemini-key-state', service.hasGeminiKey ? 'A key is saved. Leave blank to keep it.' : 'No key saved.');
  $('saved-keys').hidden = !service.hasGoogleKey && !service.hasGeminiKey;
  $('remove-google-row').hidden = !service.hasGoogleKey;
  $('remove-gemini-row').hidden = !service.hasGeminiKey;
  setText('settings-error', '');
  providerFields();
}
$('provider').addEventListener('change', providerFields);
$('model').addEventListener('input', providerFields);
$('ui-language').addEventListener('change', () => applyUiLanguage($('ui-language').value));
$('settings-open').addEventListener('click', () => { resetSettings(); $('settings').showModal(); });
$('settings-close').addEventListener('click', () => $('settings').close());
$('settings-cancel').addEventListener('click', () => $('settings').close());
$('settings').addEventListener('cancel', event => {
  if ($('settings-form').inert) event.preventDefault();
});
$('settings').addEventListener('close', () => {
  $('google-key').value = '';
  $('gemini-key').value = '';
  applyUiLanguage(savedUiLanguage);
});
$('settings-form').addEventListener('submit', async event => {
  event.preventDefault();
  if (($('remove-google').checked && $('google-key').value) || ($('remove-gemini').checked && $('gemini-key').value)) {
    setText('settings-error', 'Choose either a new key or removal, not both.');
    return;
  }
  const button = event.submitter;
  button.disabled = true;
  const form = event.currentTarget;
  form.inert = true;
  setText('settings-error', '');
  const settings = {
    provider: $('provider').value,
    geminiModel: $('model').value.trim(),
    mymemoryEmail: $('mymemory-email').value.trim(),
    googleKey: $('remove-google').checked ? '' : ($('google-key').value || null),
    geminiKey: $('remove-gemini').checked ? '' : ($('gemini-key').value || null)
  };
  try {
    if (settings.provider !== serviceAtOpen.provider || settings.geminiModel !== serviceAtOpen.geminiModel ||
        settings.mymemoryEmail !== serviceAtOpen.mymemoryEmail || settings.googleKey !== null || settings.geminiKey !== null) {
      session.invalidate();
      service = await invoke('save_service_settings', { settings });
      session.invalidate();
    }
    savedUiLanguage = uiLanguage;
    prefs.uiLanguage = savedUiLanguage;
    savePrefs();
    $('settings').close();
  } catch (error) {
    let message = String(error?.message || error);
    for (const key of [settings.googleKey, settings.geminiKey]) {
      if (key) message = message.split(key).join('[redacted]');
    }
    setText('settings-error', '{detail}', message);
  } finally {
    form.inert = false;
    button.disabled = false;
  }
});
await updateOnStartup(setText, showVersion);
try {
  service = await invoke('load_service_settings');
  if (prefs.consent && prefs.listening) start();
} catch (error) {
  setText('status', 'Needs attention');
  setText('message', 'Could not load settings: {detail}', error);
} finally {
  $('listen').disabled = false;
  $('settings-open').disabled = false;
}


