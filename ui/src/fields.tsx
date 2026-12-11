import { useEffect, useState } from 'react';
import { type Choice, type Field, request, type Row } from './api';
import { locale, t } from './i18n';

/** How a stored value reads in the table and on the detail page. */
export function Value({ field, row }: { field: Field; row: Row }) {
  const value = row[field.key];
  if (value === null || value === undefined || value === '') {
    return <span className="text-slate-400">—</span>;
  }
  switch (field.kind) {
    case 'number':
      return <span className="tabular-nums">{Number(value).toLocaleString(locale())}</span>;
    case 'boolean':
      return <>{t(value ? 'values.true_label' : 'values.false_label')}</>;
    case 'datetime':
      return <>{new Date(String(value)).toLocaleString(locale())}</>;
    case 'select':
      return (
        <span className="rounded-full bg-indigo-50 px-2 py-0.5 text-xs font-medium text-indigo-700">
          {field.options.find((o) => o.value === value)?.label ?? String(value)}
        </span>
      );
    case 'belongs_to':
      // No target: the user may not see what this points to.
      if (!field.target) return <>#{String(value)}</>;
      return (
        <a href={`#/${field.target.resource}/${value}`} className="text-indigo-600 hover:underline">
          {row._labels?.[field.key] ?? `#${value}`}
        </a>
      );
    case 'textarea':
      return <span className="whitespace-pre-wrap">{String(value)}</span>;
    case 'date':
      // Without a time, `new Date` would read it as UTC and may show the day before.
      return <>{new Date(`${value}T00:00:00`).toLocaleDateString(locale())}</>;
    case 'email':
      return <a href={`mailto:${value}`} className="text-indigo-600 hover:underline">{String(value)}</a>;
    case 'json':
      return <pre className="overflow-x-auto text-xs">{JSON.stringify(value, null, 2)}</pre>;
    default:
      return <>{String(value)}</>;
  }
}

type InputProps = {
  field: Field;
  value: unknown;
  onChange: (value: unknown) => void;
  /** Where a `belongs_to` field loads its choices from. */
  choicesUrl: string;
  onError: (e: unknown) => void;
};

function BelongsTo({ field, value, onChange, choicesUrl, onError }: InputProps) {
  const [choices, setChoices] = useState<Choice[]>();

  useEffect(() => {
    request<Choice[]>(choicesUrl).then(setChoices).catch(onError);
  }, [choicesUrl]);

  const current = String(value ?? '');
  return (
    <select
      id={field.key}
      name={field.key}
      className="input"
      disabled={!choices}
      value={current}
      onChange={(e) => onChange(e.target.value)}
    >
      <option value="">{t('form.choose')}</option>
      {/* Keep the saved value selectable even if it isn't in the list. */}
      {current && !choices?.some((c) => String(c.id) === current) && (
        <option value={current}>#{current}</option>
      )}
      {choices?.map((c) => (
        <option key={c.id} value={c.id}>{c.label}</option>
      ))}
    </select>
  );
}

export function Input(props: InputProps) {
  const { field, value, onChange } = props;
  const common = {
    id: field.key,
    name: field.key,
    className: 'input',
    placeholder: field.placeholder ?? undefined,
  };
  const text = String(value ?? '');
  switch (field.kind) {
    case 'belongs_to':
      return <BelongsTo {...props} />;
    case 'textarea':
      return <textarea {...common} rows={5} value={text} onChange={(e) => onChange(e.target.value)} />;
    case 'json':
      return (
        <textarea {...common} className="input font-mono" rows={8} spellCheck={false} value={text} onChange={(e) => onChange(e.target.value)} />
      );
    case 'date':
    case 'email':
      return <input {...common} type={field.kind} value={text} onChange={(e) => onChange(e.target.value)} />;
    case 'password':
      return (
        <input {...common} type="password" autoComplete="new-password" value={text} onChange={(e) => onChange(e.target.value)} />
      );
    case 'boolean':
      return (
        <input
          id={field.key}
          name={field.key}
          type="checkbox"
          className="size-4 accent-indigo-600"
          checked={value === true}
          onChange={(e) => onChange(e.target.checked)}
        />
      );
    case 'select':
      return (
        <select {...common} value={text} onChange={(e) => onChange(e.target.value)}>
          <option value="">{t('form.choose')}</option>
          {field.options.map((o) => (
            <option key={o.value} value={o.value}>{o.label}</option>
          ))}
        </select>
      );
    default:
      return (
        <input
          {...common}
          inputMode={field.kind === 'number' ? 'decimal' : 'text'}
          value={text}
          onChange={(e) => onChange(e.target.value)}
        />
      );
  }
}
