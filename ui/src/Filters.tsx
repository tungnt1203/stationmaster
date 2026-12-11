import { Fragment, useEffect, useState } from 'react';
import { type CustomFilter, endpoint, type Field, type Resource } from './api';
import { t } from './i18n';
import RecordSelect from './RecordSelect';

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
  if (field.kind === 'belongs_to') {
    return (
      <div className="flex items-center gap-2 text-sm text-slate-500">
        <span aria-hidden>{field.label}</span>
        <RecordSelect
          url={`${endpoint(resource)}/options/${field.key}`}
          value={value}
          onChange={onChange}
          none={t('list.all')}
          className="input w-auto"
          label={field.label}
          onError={onError}
        />
      </div>
    );
  }

  // What each filterable kind offers. The server side is `resource/list/filter.rs`.
  const options: Option[] =
    field.kind === 'boolean'
      ? [
          { value: 'true', label: t('values.true_label') },
          { value: 'false', label: t('values.false_label') },
        ]
      : field.options;

  return <Dropdown label={field.label} options={options} value={value} onChange={onChange} />;
}

type DropdownProps = { label: string; options: Option[]; value: string; onChange: (value: string) => void };

function Dropdown({ label, options, value, onChange }: DropdownProps) {
  return (
    <label className="flex items-center gap-2 text-sm text-slate-500">
      {label}
      <select className="input w-auto" value={value} onChange={(e) => onChange(e.target.value)}>
        <option value="">{t('list.all')}</option>
        {options.map((o) => (
          <option key={o.value} value={o.value}>{o.label}</option>
        ))}
      </select>
    </label>
  );
}

/** A typed filter, applied after a pause in typing. */
function TextFilter({ label, value, onChange }: Omit<DropdownProps, 'options'>) {
  const [text, setText] = useState(value);

  useEffect(() => {
    if (text === value) return;
    const timer = setTimeout(() => onChange(text), 300);
    return () => clearTimeout(timer);
  }, [text]);

  return (
    <label className="flex items-center gap-2 text-sm text-slate-500">
      {label}
      <input className="input w-40" type="search" value={text} onChange={(e) => setText(e.target.value)} />
    </label>
  );
}

function Custom({ filter, value, onChange }: { filter: CustomFilter } & Pick<DropdownProps, 'value' | 'onChange'>) {
  return filter.choices ? (
    <Dropdown label={filter.label} options={filter.choices} value={value} onChange={onChange} />
  ) : (
    <TextFilter label={filter.label} value={value} onChange={onChange} />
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
      {resource.filters.map((f) => (
        <Custom key={f.key} filter={f} value={values[f.key] ?? ''} onChange={(value) => onChange(f.key, value)} />
      ))}
    </>
  );
}
