import { Fragment, useEffect, useState } from 'react';
import { type Choice, endpoint, type Field, request, type Resource } from './api';
import { t } from './i18n';

type Option = { value: string; label: string };

type Props = {
  resource: Resource;
  fields: Field[];
  values: Record<string, string>;
  onChange: (key: string, value: string) => void;
  onError: (e: unknown) => void;
};

type FilterProps = Pick<Props, 'resource' | 'onError'> & {
  field: Field;
  value: string;
  onChange: (value: string) => void;
};

/** Kinds narrowed by a "from" and a "to" rather than one choice. */
const isRange = (field: Field) => ['number', 'date', 'datetime'].includes(field.kind);

/** The two ends; their values are kept as `price.from` and `price.to`. */
function Range({ field, values, onChange }: { field: Field } & Pick<Props, 'values' | 'onChange'>) {
  const number = field.kind === 'number';
  return (
    <fieldset className="flex items-center gap-2 text-sm text-slate-500">
      <legend className="float-left mr-2">{field.label}</legend>
      {(['from', 'to'] as const).map((end) => (
        <Fragment key={end}>
          {end === 'to' && <span aria-hidden>–</span>}
          <input
            type={number ? 'number' : 'date'}
            step={number ? 'any' : undefined}
            className={`input ${number ? 'w-28' : 'w-auto'}`}
            aria-label={`${field.label} ${t(`list.${end}`)}`}
            placeholder={t(`list.${end}`)}
            title={t(`list.${end}`)}
            value={values[`${field.key}.${end}`] ?? ''}
            onChange={(e) => onChange(`${field.key}.${end}`, e.target.value)}
          />
        </Fragment>
      ))}
    </fieldset>
  );
}

function Filter({ resource, field, value, onChange, onError }: FilterProps) {
  const [choices, setChoices] = useState<Option[]>([]);

  useEffect(() => {
    if (field.kind !== 'belongs_to') return;
    request<Choice[]>(`${endpoint(resource)}/options/${field.key}`)
      .then((all) => setChoices(all.map((c) => ({ value: String(c.id), label: c.label }))))
      .catch(onError);
  }, [resource.name, field.key]);

  // What each filterable kind offers. The server side is `resource/filter.rs`.
  const options: Option[] =
    field.kind === 'boolean'
      ? [
          { value: 'true', label: t('values.true_label') },
          { value: 'false', label: t('values.false_label') },
        ]
      : field.kind === 'select'
        ? field.options
        : choices;

  return (
    <label className="flex items-center gap-2 text-sm text-slate-500">
      {field.label}
      <select className="input w-auto" value={value} onChange={(e) => onChange(e.target.value)}>
        <option value="">{t('list.all')}</option>
        {options.map((o) => (
          <option key={o.value} value={o.value}>{o.label}</option>
        ))}
      </select>
    </label>
  );
}

export default function Filters({ resource, fields, values, onChange, onError }: Props) {
  return (
    <>
      {fields.map((f) =>
        isRange(f) ? (
          <Range key={f.key} field={f} values={values} onChange={onChange} />
        ) : (
          <Filter
            key={f.key}
            resource={resource}
            field={f}
            value={values[f.key] ?? ''}
            onChange={(value) => onChange(f.key, value)}
            onError={onError}
          />
        ),
      )}
    </>
  );
}
