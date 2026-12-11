import { type FormEvent, useEffect, useRef, useState } from 'react';
import { ApiError, endpoint, type Id, request, type Resource, shortId } from './api';
import { Input } from './fields';
import { t } from './i18n';

type Props = {
  resource: Resource;
  /** The records to change. */
  ids: Id[];
  /** Called after saving, with what to say about it. */
  onDone: (message: string) => void;
  onError: (e: unknown) => void;
};

/** A button that changes the same fields on every selected record. */
export default function BulkEdit({ resource, ids, onDone, onError }: Props) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" className="btn" disabled={ids.length === 0} onClick={() => setOpen(true)}>
        {t('actions.edit')}
      </button>
      {open && ids.length > 0 && (
        <Dialog
          resource={resource}
          ids={ids}
          onDone={(message) => {
            setOpen(false);
            onDone(message);
          }}
          onCancel={() => setOpen(false)}
          onError={onError}
        />
      )}
    </>
  );
}

type Result = { saved: number; failed: { id: Id; message: string }[] };

function Dialog({ resource, ids, onDone, onCancel, onError }: Props & { onCancel: () => void }) {
  const fields = resource.fields.filter((f) => resource.bulk.includes(f.key));
  const [values, setValues] = useState<Record<string, unknown>>({});
  // Only the ticked fields change; the others are left as each record has them.
  const [ticked, setTicked] = useState<string[]>([]);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);

  // `showModal` rather than the `open` attribute, to trap focus and close on Esc.
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
  }, []);

  const tick = (key: string, on: boolean) =>
    setTicked((keys) => (on ? [...keys.filter((k) => k !== key), key] : keys.filter((k) => k !== key)));

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setErrors({});
    setSaving(true);
    const changes = Object.fromEntries(
      fields
        .filter((f) => ticked.includes(f.key))
        .map((f) => [f.key, values[f.key] ?? (f.kind === 'boolean' ? false : null)]),
    );
    request<Result>(`${endpoint(resource)}/bulk`, 'POST', { ids, changes })
      .then(({ saved, failed }) => {
        const reasons = failed.map((f) => `#${shortId(f.id)}: ${f.message}`).join('; ');
        const said = t('bulk.saved', { count: saved });
        onDone(failed.length ? `${said} ${t('bulk.failed', { count: failed.length, reasons })}` : said);
      })
      .catch((e) => {
        if (e instanceof ApiError && e.status === 422 && Object.keys(e.fields).length > 0) setErrors(e.fields);
        else onError(e);
      })
      .finally(() => setSaving(false));
  };

  return (
    <dialog
      ref={dialog}
      aria-label={t('bulk.title', { count: ids.length })}
      onClose={onCancel}
      className="card m-auto w-[calc(100%-2rem)] max-w-md text-left text-sm text-slate-900 backdrop:bg-slate-900/40"
    >
      <form onSubmit={submit} noValidate className="space-y-4 p-5">
        <h2 className="text-lg font-semibold">{t('bulk.title', { count: ids.length })}</h2>
        <p className="text-slate-500">{t('bulk.hint')}</p>
        {fields.map((f) => (
          <div key={f.key}>
            <label className="mb-1 flex items-center gap-2 font-medium text-slate-600">
              <input
                type="checkbox"
                className="size-4 accent-indigo-600"
                checked={ticked.includes(f.key)}
                onChange={(e) => tick(f.key, e.target.checked)}
              />
              {f.label}
            </label>
            <div className={ticked.includes(f.key) ? '' : 'opacity-50'}>
              <Input
                field={f}
                value={values[f.key]}
                onChange={(v) => {
                  setValues((c) => ({ ...c, [f.key]: v }));
                  tick(f.key, true);
                }}
                choicesUrl={`${endpoint(resource)}/options/${f.key}`}
                uploadUrl=""
                onError={onError}
              />
            </div>
            {errors[f.key] && <p role="alert" className="mt-1 text-red-600">{errors[f.key]}</p>}
          </div>
        ))}
        <div className="flex justify-end gap-2">
          <button type="button" className="btn" onClick={onCancel}>{t('actions.cancel')}</button>
          <button type="submit" className="btn-primary" disabled={saving || ticked.length === 0}>{t('actions.save')}</button>
        </div>
      </form>
    </dialog>
  );
}
