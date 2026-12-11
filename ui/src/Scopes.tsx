import type { Resource } from './api';
import { t } from './i18n';

type Props = { scopes: Resource['scopes']; current: string; onChange: (key: string) => void };

/** Tabs over a list: everything, then each scope. */
export default function Scopes({ scopes, current, onChange }: Props) {
  if (scopes.length === 0) return null;
  return (
    <div className="flex gap-1 overflow-x-auto border-b border-slate-200 px-3 pt-2">
      {[{ key: '', label: t('list.all') }, ...scopes].map((s) => (
        <button
          key={s.key}
          type="button"
          aria-pressed={s.key === current}
          className="cursor-pointer whitespace-nowrap border-b-2 border-transparent px-3 py-2 text-sm text-slate-500 hover:text-slate-900 aria-pressed:border-indigo-600 aria-pressed:font-medium aria-pressed:text-indigo-700"
          onClick={() => onChange(s.key)}
        >
          {s.label}
        </button>
      ))}
    </div>
  );
}
