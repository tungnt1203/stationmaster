export type Locale = {
  title: string;
  locale: string;
  locales: { code: string; name: string }[];
  messages: Record<string, string>;
};

const CHOICE = 'stationmaster_locale';

// `?locale=en` is a choice too: remember it.
const fromUrl = new URLSearchParams(location.search).get('locale');
if (fromUrl) localStorage.setItem(CHOICE, fromUrl);

/** The language the user picked, if any. The server decides otherwise. */
export const chosenLocale = () => localStorage.getItem(CHOICE);

/** Switch language. Reloads, so every label comes back translated. */
export function chooseLocale(code: string) {
  localStorage.setItem(CHOICE, code);
  const url = new URL(location.href);
  url.searchParams.delete('locale');
  // Changing only the hash wouldn't reload, so replace then reload.
  history.replaceState(null, '', url);
  location.reload();
}

let current: Locale = { title: 'Admin', locale: 'en', locales: [], messages: {} };

/** Set once, before anything that shows text is rendered. */
export function setLocale(next: Locale) {
  current = next;
  document.documentElement.lang = next.locale;
  document.title = next.title;
}

export const locale = () => current.locale;
export const locales = () => current.locales;

/** Look up `key`, filling in each `%{name}` placeholder. */
export function t(key: string, values: Record<string, string | number> = {}) {
  return Object.entries(values).reduce(
    (text, [name, value]) => text.replaceAll(`%{${name}}`, String(value)),
    current.messages[key] ?? key,
  );
}
