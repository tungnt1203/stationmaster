import { type FormEvent, useEffect, useState } from 'react';
import { ApiError, endpoint, type Field, request, type Resource, type Row, titleOf } from './api';
import { Input } from './fields';
import { t } from './i18n';
import { listPage } from './listUrl';
import Sections from './Sections';

type Props = {
  resource: Resource;
  id?: string;
  /** For a new record started from another's page: its id, and that resource. */
  start?: URLSearchParams;
  onError: (e: unknown) => void;
};

const jsonText = (value: unknown) => (value === null ? '' : JSON.stringify(value, null, 2));

/** A loaded record as the form edits it: JSON as text. */
const editable = (fields: Field[], row: Row): Record<string, unknown> => ({
  ...row,
  ...Object.fromEntries(fields.filter((f) => f.kind === 'json').map((f) => [f.key, jsonText(row[f.key])])),
});

/** What a new record's form starts with. */
const defaults = (fields: Field[]) =>
  Object.fromEntries(
    fields
      .filter((f) => f.default !== null)
      .map((f) => [f.key, f.kind === 'json' ? jsonText(f.default) : f.default]),
  );

export default function Form({ resource, id, start, onError }: Props) {
  const fields = resource.fields.filter((f) => !f.readonly && f.on_form);
  const base = `#/${resource.name}`;
  // The relations the address fills in, and where it came from.
  const given = fields.filter((f) => f.kind === 'belongs_to' && start?.has(f.key));
  const from = start?.get('from');
  const parent = from && given.length > 0 ? `#/${from}/${start!.get(given[0].key)}` : undefined;
  const back = id ? `${base}/${id}` : (parent ?? listPage(resource.name));
  const [values, setValues] = useState<Record<string, unknown> | undefined>(
    id ? undefined : { ...defaults(fields), ...Object.fromEntries(given.map((f) => [f.key, start!.get(f.key)])) },
  );
  const [errors, setErrors] = useState<Record<string, string>>({});
  // Why a save was refused, when it isn't about one field.
  const [refusal, setRefusal] = useState('');
  const [saving, setSaving] = useState(false);
  const [uploads, setUploads] = useState(0);
  // Files as they were loaded: sending one back unchanged isn't needed.
  const [saved, setSaved] = useState<Row>();
  // The heading keeps the saved title while the user edits.
  const [title, setTitle] = useState<string>();
  // The record as someone else saved it while this form was open.
  const [theirs, setTheirs] = useState<Row>();

  const show = (row: Row) => {
    setSaved(row);
    if (row._title) setTitle(titleOf(resource, id!, row));
    setValues(editable(fields, row));
  };

  useEffect(() => {
    if (!id) return;
    request<Row>(endpoint(resource, id)).then(show).catch(onError);
  }, []);

  /** Save what's in the form over `version` of the record. */
  const save = (version?: unknown) => {
    setSaving(true);
    setErrors({});
    setRefusal('');
    setTheirs(undefined);
    const unchanged = (f: Field) => f.kind === 'file' && saved && values?.[f.key] === saved[f.key];
    const body = { ...values };
    if (version !== undefined) body._version = version;
    for (const f of fields.filter(unchanged)) delete body[f.key];
    request<Row>(endpoint(resource, id), id ? 'PUT' : 'POST', body)
      .then((row) => {
        // Back to the record it was added to, where it's now listed.
        location.hash = parent ?? `${base}/${row.id}`;
      })
      .catch((e) => {
        // Changed meanwhile: fetch it, to say what's different.
        if (id && e instanceof ApiError && e.status === 409) {
          return request<Row>(endpoint(resource, id)).then(setTheirs).catch(onError);
        }
        if (!(e instanceof ApiError && e.status === 422)) return onError(e);
        const wrong = Object.entries(e.fields);
        setErrors(e.fields);
        // What isn't about an input on this form is said below it.
        const unseen = wrong.filter(([key]) => !fields.some((f) => f.key === key));
        setRefusal(wrong.length ? unseen.map(([, message]) => message).join(', ') : e.message);
      })
      .finally(() => setSaving(false));
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    save();
  };

  /** The fields they changed since this form loaded the record. */
  const changed =
    theirs && saved ? fields.filter((f) => JSON.stringify(theirs[f.key]) !== JSON.stringify(saved[f.key])) : [];

  return (
    <>
      <h1 className="mb-4 text-2xl font-semibold">
        {id
          ? title
            ? t('form.edit_record', { title })
            : t('form.edit_title', { resource: resource.label, id })
          : t('form.new_title', { resource: resource.label })}
      </h1>
      {values && (
        <form onSubmit={submit} noValidate className="space-y-6">
          <Sections
            resource={resource}
            fields={fields}
            errors={errors}
            render={(group) => (
              <div className="divide-y divide-slate-100">
                {group.map((f) => (
                  <div key={f.key} className="gap-4 px-6 py-4 sm:grid sm:grid-cols-4">
                    <label htmlFor={f.key} className="pt-2 text-sm font-medium text-slate-500">
                      {f.label}
                      {/* A saved password may be left blank. */}
                      {f.required && !(id && f.kind === 'password') && <span className="text-red-500"> *</span>}
                    </label>
                    {/* The record it's being added to is settled. */}
                    <fieldset className="min-w-0 sm:col-span-3" disabled={parent !== undefined && given.includes(f)}>
                      <Input
                        field={f}
                        value={values[f.key]}
                        onChange={(v) => setValues((c) => ({ ...c, [f.key]: v }))}
                        choicesUrl={`${endpoint(resource)}/options/${f.key}`}
                        uploadUrl={`${endpoint(resource)}/uploads/${f.key}`}
                        savedUrl={
                          id && saved && values[f.key] === saved[f.key] ? `${endpoint(resource, id)}/files/${f.key}` : undefined
                        }
                        onBusy={(busy) => setUploads((n) => n + (busy ? 1 : -1))}
                        onError={onError}
                      />
                      {f.help && <p className="mt-1 text-sm text-slate-500">{f.help}</p>}
                      {errors[f.key] && <p role="alert" className="mt-1 text-sm text-red-600">{errors[f.key]}</p>}
                      {changed.includes(f) && <p className="mt-1 text-sm text-amber-700">{t('conflict.field')}</p>}
                    </fieldset>
                  </div>
                ))}
              </div>
            )}
          />
          {theirs && (
            <div role="alert" className="rounded-md border border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-900">
              <p className="font-medium">{t('conflict.title')}</p>
              {changed.length > 0 && (
                <p className="mt-1">{t('conflict.changed', { fields: changed.map((f) => f.label).join(', ') })}</p>
              )}
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  className="btn"
                  onClick={() => {
                    show(theirs);
                    setTheirs(undefined);
                  }}
                >
                  {t('conflict.reload')}
                </button>
                <button type="button" className="btn" disabled={saving} onClick={() => save(theirs._version)}>
                  {t('conflict.overwrite')}
                </button>
              </div>
            </div>
          )}
          {refusal && (
            <p role="alert" className="rounded-md border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700">
              {refusal}
            </p>
          )}
          <div className="card flex justify-end gap-2 px-6 py-3">
            <a href={back} className="btn">{t('actions.cancel')}</a>
            <button type="submit" className="btn-primary" disabled={saving || uploads > 0}>{t('actions.save')}</button>
          </div>
        </form>
      )}
    </>
  );
}
