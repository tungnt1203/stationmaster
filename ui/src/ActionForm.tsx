import { type FormEvent, useEffect, useRef, useState } from 'react';
import { ApiError, type CustomAction } from './api';
import { Input } from './fields';
import { t } from './i18n';

type Props = {
  action: CustomAction;
  running: boolean;
  onRun: (input: Record<string, unknown>) => Promise<void>;
  onCancel: () => void;
  onError: (e: unknown) => void;
};

/** A dialog asking for what an action needs before it runs. */
export default function ActionForm({ action, running, onRun, onCancel, onError }: Props) {
  const [values, setValues] = useState<Record<string, unknown>>(() =>
    Object.fromEntries(action.fields.filter((f) => f.default !== null).map((f) => [f.key, f.default])),
  );
  const [errors, setErrors] = useState<Record<string, string>>({});
  const dialog = useRef<HTMLDialogElement>(null);

  // `showModal` rather than the `open` attribute, to trap focus and close on Esc.
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
  }, []);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setErrors({});
    onRun(values).catch((e) => {
      if (e instanceof ApiError && e.status === 422 && Object.keys(e.fields).length > 0) setErrors(e.fields);
      else onError(e);
    });
  };

  return (
    <dialog
      ref={dialog}
      aria-label={action.label}
      onClose={onCancel}
      className="card m-auto w-[calc(100%-2rem)] max-w-md text-left text-sm text-slate-900 backdrop:bg-slate-900/40"
    >
    <form onSubmit={submit} noValidate className="space-y-3 p-5">
      <h2 className="text-lg font-semibold">{action.label}</h2>
      {action.fields.map((f) => (
        <div key={f.key}>
          <label htmlFor={f.key} className="mb-1 block font-medium text-slate-500">
            {f.label}
            {f.required && <span className="text-red-500"> *</span>}
          </label>
          <Input
            field={f}
            value={values[f.key]}
            onChange={(v) => setValues((c) => ({ ...c, [f.key]: v }))}
            choicesUrl=""
            uploadUrl=""
            onError={onError}
          />
          {f.help && <p className="mt-1 text-slate-500">{f.help}</p>}
          {errors[f.key] && <p role="alert" className="mt-1 text-red-600">{errors[f.key]}</p>}
        </div>
      ))}
      <div className="flex justify-end gap-2">
        <button type="button" className="btn" onClick={onCancel}>{t('actions.cancel')}</button>
        <button type="submit" className="btn-primary" disabled={running}>{action.label}</button>
      </div>
    </form>
    </dialog>
  );
}
