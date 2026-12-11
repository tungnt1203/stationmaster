import { useEffect, useState } from 'react';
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
      {fields.map((f) => (
        <Filter
          key={f.key}
          resource={resource}
          field={f}
          value={values[f.key] ?? ''}
          onChange={(value) => onChange(f.key, value)}
          onError={onError}
        />
      ))}
    </>
  );
}
