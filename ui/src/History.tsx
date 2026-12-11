import { useEffect, useState } from 'react';
import { endpoint, type Field, fileName, type Id, request, type Resource, shortId } from './api';
import { locale, t } from './i18n';

type Entry = {
  id: number;
  action: 'create' | 'update' | 'delete' | 'restore' | 'force_delete' | 'action';
  /** The action's name, for `action`. */
  label: string | null;
  user: string;
  at: string;
  /** By field: before and after, or `null` when the values are secret. */
  changes: Record<string, [unknown, unknown] | null>;
};

function words(field: Field, value: unknown): string {
  if (value === null || value === undefined || value === '') return '—';
  if (Array.isArray(value)) return value.length ? value.map((id: Id) => `#${shortId(id)}`).join(', ') : '—';
  switch (field.kind) {
    case 'boolean':
      return t(value ? 'values.true_label' : 'values.false_label');
    case 'select':
      return field.options.find((o) => o.value === value)?.label ?? String(value);
    case 'belongs_to':
      return `#${shortId(value as Id)}`;
    case 'file':
      return fileName(String(value));
    default:
      return typeof value === 'object' ? JSON.stringify(value) : String(value);
  }
}

type Props = {
  resource: Resource;
  id: string;
  /** Changes when the record does, to load the history again. */
  version: unknown;
  onError: (e: unknown) => void;
};

/** What has happened to a record, newest first. */
export default function History({ resource, id, version, onError }: Props) {
  const [entries, setEntries] = useState<Entry[]>();

  useEffect(() => {
    request<Entry[]>(`${endpoint(resource, id)}/history`).then(setEntries).catch(onError);
  }, [version]);

  if (!entries) return null;
  return (
    <section className="mt-8">
      <h2 className="mb-2 text-lg font-semibold">{t('history.title')}</h2>
      <ol className="card divide-y divide-slate-100 text-sm">
        {entries.length === 0 && <li className="px-6 py-4 text-slate-500">{t('history.empty')}</li>}
        {entries.map((entry) => (
          <li key={entry.id} className="px-6 py-3">
            <div className="flex flex-wrap justify-between gap-2">
              <span>
                <span className="font-medium">{entry.user}</span>{' '}
                {t(`history.${entry.action}`, { action: entry.label ?? '' })}
              </span>
              <time className="text-slate-500">{new Date(entry.at).toLocaleString(locale())}</time>
            </div>
            {resource.fields
              .filter((f) => f.key in entry.changes)
              .map((f) => {
                const change = entry.changes[f.key];
                return (
                  <div key={f.key} className="mt-1 break-words text-slate-500">
                    {f.label}:{' '}
                    {change ? (
                      <>
                        <span className="line-through">{words(f, change[0])}</span> →{' '}
                        <span className="text-slate-800">{words(f, change[1])}</span>
                      </>
                    ) : (
                      t('history.changed')
                    )}
                  </div>
                );
              })}
          </li>
        ))}
      </ol>
    </section>
  );
}
