import english from './en.json';

const languages = [
  { code: 'en', name: 'English' },
  { code: 'ar', name: 'العربية', dir: 'rtl' },
  { code: 'es', name: 'Español' },
  { code: 'fr', name: 'Français' },
  { code: 'de', name: 'Deutsch' },
  { code: 'pt', name: 'Português' },
  { code: 'ru', name: 'Русский' },
  { code: 'zh', name: '简体中文', lang: 'zh-Hans' },
  { code: 'ja', name: '日本語' },
  { code: 'ko', name: '한국어' },
  { code: 'tr', name: 'Türkçe' },
];
const dictionaries = import.meta.glob(['./*.json', '!./en.json'], { import: 'default' });
const storageKey = 'solace.lang';
const picker = document.querySelector('.language-picker');
const toggle = document.getElementById('language-toggle');
const menu = document.getElementById('language-options');
const badge = document.getElementById('language-code');
const check = document.getElementById('language-check');
const description = document.querySelector('meta[name="description"]');
const texts = document.querySelectorAll('[data-i18n]');
const labels = document.querySelectorAll('[data-i18n-label]');
const images = document.querySelectorAll('[data-i18n-alt]');
let activeCode = 'en';
let request = 0;

const options = languages.map(({ code, name, dir, lang }) => {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'language-option';
  button.dataset.language = code;

  const text = document.createElement('bdi');
  text.lang = lang ?? code;
  text.dir = dir ?? 'ltr';
  text.textContent = name;
  button.append(text, check.content.cloneNode(true));
  button.addEventListener('click', () => {
    setMenuOpen(false, true);
    void selectLanguage(code, true);
  });
  menu.append(button);
  return button;
});

function applyLanguage(language, dictionary) {
  const copy = { ...english, ...dictionary };
  const { code, name, dir, lang } = language;
  activeCode = code;
  document.documentElement.lang = lang ?? code;
  document.documentElement.dir = dir ?? 'ltr';
  document.title = copy.pageTitle;
  description.content = copy.pageDescription;

  for (const node of texts) node.textContent = copy[node.dataset.i18n];
  for (const node of labels) node.setAttribute('aria-label', copy[node.dataset.i18nLabel]);
  for (const node of images) node.alt = copy[node.dataset.i18nAlt];

  badge.lang = lang ?? code;
  badge.textContent = code === 'ar' ? name : code.toUpperCase();
  toggle.setAttribute('aria-label', `${copy.chooseLanguage} (${name})`);
  menu.setAttribute('aria-label', copy.chooseLanguage);
  for (const option of options) {
    option.setAttribute('aria-pressed', String(option.dataset.language === activeCode));
  }
}

async function selectLanguage(code, remember = false) {
  const language = languages.find((entry) => entry.code === code);
  if (!language) return;
  const revision = ++request;
  let dictionary;
  try {
    dictionary = code === 'en' ? english : await dictionaries[`./${code}.json`]();
  } catch (error) {
    console.warn('Could not load the language', code, error);
    return;
  }
  if (revision !== request) return;
  applyLanguage(language, dictionary);
  if (remember) {
    try {
      localStorage.setItem(storageKey, code);
    } catch {
      // The language still applies for this visit.
    }
  }
}

function setMenuOpen(open, returnFocus = false) {
  menu.hidden = !open;
  toggle.setAttribute('aria-expanded', String(open));
  if (open) options.find((option) => option.dataset.language === activeCode).focus();
  if (returnFocus) toggle.focus();
}

toggle.addEventListener('click', () => setMenuOpen(menu.hidden, !menu.hidden));
picker.addEventListener('focusout', (event) => {
  if (!menu.hidden && !picker.contains(event.relatedTarget)) setMenuOpen(false);
});
document.addEventListener('pointerdown', (event) => {
  if (!menu.hidden && !picker.contains(event.target)) setMenuOpen(false);
});
picker.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !menu.hidden) {
    event.preventDefault();
    setMenuOpen(false, true);
    return;
  }
  const movement = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  if (!movement && event.key !== 'Home' && event.key !== 'End') return;
  if (menu.hidden && !movement) return;
  event.preventDefault();
  if (menu.hidden) {
    setMenuOpen(true);
    return;
  }

  const index = options.indexOf(document.activeElement);
  const next = event.key === 'Home'
    ? 0
    : event.key === 'End'
      ? options.length - 1
      : (index + movement + options.length) % options.length;
  options[next].focus();
});

applyLanguage(languages[0], english);
try {
  const saved = localStorage.getItem(storageKey);
  if (saved && saved !== 'en') void selectLanguage(saved);
} catch {
  // English is available even when browser storage is blocked.
}
