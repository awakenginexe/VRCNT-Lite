// Searchable language picker. The hidden <select> stays the source of truth that app.js reads and listens to.

// Languages without a country, or whose CLDR country flag would be disputed, get a code badge instead.
const NO_FLAG = new Set(['ab', 'bo', 'ca', 'ckb', 'eu', 'gl', 'kmr', 'ku', 'la', 'rom', 'ug', 'yi']);
const CHEVRON = '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6l6 -6"/></svg>';
const SEARCH = '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 10a7 7 0 1 0 14 0a7 7 0 1 0 -14 0"/><path d="M21 21l-6 -6"/></svg>';

export function flagFor(code) {
  let locale;
  try {
    locale = new Intl.Locale(code).maximize();
  } catch {
    return { badge: code.split('-')[0].toUpperCase() };
  }
  if (NO_FLAG.has(locale.language) || !/^[A-Z]{2}$/.test(locale.region ?? '')) {
    return { badge: locale.language.toUpperCase() };
  }
  // Regional indicator letters A-Z start at U+1F1E6.
  return { flag: String.fromCodePoint(...[...locale.region].map(letter => letter.charCodeAt(0) + 0x1F1A5)) };
}

const fold = text => text.normalize('NFKD').replace(/\p{M}/gu, '').toLowerCase();

export function searchLanguages(languages, query) {
  const q = fold(query.trim());
  if (!q) return languages;
  const ranked = [];
  for (const language of languages) {
    const labels = [fold(language.label)];
    if (language.englishLabel) labels.push(fold(language.englishLabel));
    let rank;
    if (language.code.toLowerCase() === q || labels.some(label => label.startsWith(q))) rank = 0;
    else if (labels.some(label => label.split(/[\s()·,/-]+/u).some(word => word.startsWith(q)))) rank = 1;
    else if (labels.some(label => label.includes(q))) rank = 2;
    else continue;
    ranked.push({ language, rank });
  }
  return ranked.sort((a, b) => a.rank - b.rank).map(entry => entry.language);
}

function node(tag, className, text) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text !== undefined) element.textContent = text;
  return element;
}

function languageParts(language) {
  const [name, native = ''] = language.label.split(' · ');
  const { flag, badge } = flagFor(language.code);
  const mark = node('span', flag ? 'flag' : 'flag badge', flag ?? badge);
  mark.setAttribute('aria-hidden', 'true');
  return [mark, node('span', 'name', name), node('span', 'native', native)];
}

export function attachPicker(select, languages, t = text => text, selected = select.value) {
  const id = select.id;
  const label = select.parentElement.querySelector('.lang-label');

  const trigger = node('button', 'lang-trigger');
  trigger.type = 'button';
  trigger.id = `${id}-trigger`;
  trigger.setAttribute('aria-haspopup', 'listbox');
  trigger.setAttribute('aria-expanded', 'false');

  const panel = node('div', 'lang-panel');
  panel.id = `${id}-panel`;
  panel.popover = 'auto';
  const field = node('label', 'lang-search-field');
  field.innerHTML = SEARCH;
  const search = node('input', 'lang-search');
  Object.assign(search, { type: 'text', autocomplete: 'off', spellcheck: false });
  search.setAttribute('role', 'combobox');
  search.setAttribute('aria-expanded', 'true');
  search.setAttribute('aria-autocomplete', 'list');
  search.setAttribute('aria-controls', `${id}-list`);
  field.append(search);
  const list = node('ul', 'lang-list');
  list.id = `${id}-list`;
  list.setAttribute('role', 'listbox');
  const empty = node('p', 'lang-empty');
  panel.append(field, list, empty);
  select.parentElement.append(trigger, panel);
  trigger.popoverTargetElement = panel;

  let shown = languages;
  let active = -1;

  function showSelected() {
    const language = languages.find(option => option.code === select.value);
    if (!language) return;
    trigger.replaceChildren(...languageParts(language));
    trigger.insertAdjacentHTML('beforeend', CHEVRON);
    trigger.setAttribute('aria-label', `${label.textContent}: ${language.label}`);
  }

  function render() {
    shown = searchLanguages(languages, search.value);
    list.replaceChildren(...shown.map((language, index) => {
      const item = node('li', 'lang-option');
      item.id = `${id}-option-${index}`;
      item.dataset.index = index;
      item.setAttribute('role', 'option');
      item.setAttribute('aria-selected', String(language.code === select.value));
      item.append(...languageParts(language));
      return item;
    }));
    empty.hidden = shown.length > 0;
    active = -1;
  }

  function setActive(index, scroll = 'nearest') {
    list.children[active]?.classList.remove('active');
    active = Math.min(Math.max(index, 0), shown.length - 1);
    const item = list.children[active];
    if (!item) {
      search.removeAttribute('aria-activedescendant');
      return;
    }
    item.classList.add('active');
    search.setAttribute('aria-activedescendant', item.id);
    if (scroll) item.scrollIntoView({ block: scroll });
  }

  function choose(index) {
    const language = shown[index];
    if (!language) return;
    panel.hidePopover();
    trigger.focus();
    if (language.code !== select.value) {
      select.value = language.code;
      select.dispatchEvent(new Event('change'));
    }
  }

  panel.addEventListener('beforetoggle', event => {
    const open = event.newState === 'open';
    trigger.setAttribute('aria-expanded', String(open));
    if (open) {
      search.value = '';
      render();
    }
  });
  panel.addEventListener('toggle', event => {
    if (event.newState !== 'open') return;
    setActive(shown.findIndex(language => language.code === select.value), 'center');
    search.focus();
  });
  search.addEventListener('input', () => {
    render();
    setActive(0);
  });
  search.addEventListener('keydown', event => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      setActive(active + (event.key === 'ArrowDown' ? 1 : -1));
    } else if (event.key === 'Enter') {
      event.preventDefault();
      choose(active);
    }
  });
  list.addEventListener('click', event => {
    const item = event.target.closest('.lang-option');
    if (item) choose(Number(item.dataset.index));
  });
  list.addEventListener('pointermove', event => {
    const item = event.target.closest('.lang-option');
    if (item && Number(item.dataset.index) !== active) setActive(Number(item.dataset.index), false);
  });
  select.addEventListener('change', showSelected);

  function refresh(items, code = select.value) {
    languages = items;
    select.replaceChildren(...items.map(language => new Option(language.label, language.code)));
    if (code) select.value = code;
    search.placeholder = t('Search languages');
    search.setAttribute('aria-label', t(id === 'source' ? 'Search spoken languages' : 'Search translation languages'));
    list.setAttribute('aria-label', label.textContent);
    empty.textContent = t('No languages match.');
    showSelected();
    if (panel.matches(':popover-open')) {
      render();
      setActive(shown.findIndex(language => language.code === select.value));
    }
  }
  refresh(languages, selected);
  return refresh;
}
