import { chooseLocale, locale, locales } from './i18n';

/** Hidden when the app offers only one language. */
export default function LocaleSwitcher() {
  if (locales().length < 2) return null;
  return (
    <select
      aria-label="Language"
      className="rounded-md border border-slate-300 bg-white px-2 py-1 text-sm"
      value={locale()}
      onChange={(e) => chooseLocale(e.target.value)}
    >
      {locales().map((l) => (
        <option key={l.code} value={l.code}>{l.name}</option>
      ))}
    </select>
  );
}
