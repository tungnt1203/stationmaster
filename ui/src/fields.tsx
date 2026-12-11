import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import { download, type Field, fileName, type Row, upload, type Id, shortId } from './api';
import { useChoices, useMatches, useNamed } from './choices';
import Custom, { componentFor } from './Custom';
import { locale, t } from './i18n';
import Picture, { imageType } from './Picture';
import RecordSelect from './RecordSelect';

// The editor is bigger than the rest of the panel: fetch it only when needed.
const RichEditor = lazy(() => import('./RichEditor'));

/** The words of some HTML. Parsing this way runs nothing. */
export const textOf = (html: string) =>
  new DOMParser().parseFromString(html.replace(/<(br|\/div|\/p|\/li|\/h\d)>/g, '$& '), 'text/html').body.textContent ?? '';

type ValueProps = {
  field: Field;
  row: Row;
  recordUrl: string;
  /** Room to show more, as on the detail page. */
  large?: boolean;
};

/** How a stored value reads in the table and on the detail page. */
export function Value({ field, row, recordUrl, large }: ValueProps) {
  const value = row[field.key];
  if (value === null || value === undefined || value === '' || (Array.isArray(value) && value.length === 0)) {
    return <span className="text-slate-400">—</span>;
  }
  const show = componentFor(field)?.show;
  if (show) {
    return <Custom redraw={row} draw={(el) => show(el, value, { field, record: row })} fallback={String(value)} />;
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
    case 'file': {
      const path = String(value);
      const name = fileName(path);
      const url = `${recordUrl}/files/${field.key}`;
      const image = imageType(path) !== undefined;
      return (
        <button
          type="button"
          title={name}
          className="flex cursor-pointer flex-col items-start gap-2 text-indigo-600 hover:underline"
          onClick={() => download(url, name).catch((e) => window.alert(e.message))}
        >
          {image && <Picture source={url} path={path} large={large} />}
          {/* In the table, a picture speaks for itself. */}
          {(large || !image) && name}
        </button>
      );
    }
    case 'many_to_many': {
      const names = row._labels?.[field.key];
      return (
        <span className="flex flex-wrap gap-1">
          {(value as Id[]).map((id, i) => {
            const chip = 'rounded-full bg-slate-100 px-2 py-0.5 text-xs';
            const name = Array.isArray(names) ? names[i] : `#${shortId(id)}`;
            return field.target ? (
              <a key={id} href={`#/${field.target.resource}/${id}`} className={`${chip} text-indigo-600 hover:underline`}>
                {name}
              </a>
            ) : (
              <span key={id} className={chip}>{name}</span>
            );
          })}
        </span>
      );
    }
    case 'rich_text':
      // The server has already cleaned it.
      return large ? (
        <div className="rich-text" dangerouslySetInnerHTML={{ __html: String(value) }} />
      ) : (
        <>{textOf(String(value))}</>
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
  /** Where a `file` field sends its file. */
  uploadUrl: string;
  /** Where the file already saved in a `file` field can be fetched. */
  savedUrl?: string;
  /** Told when an upload starts and ends, so the form can wait for it. */
  onBusy?: (busy: boolean) => void;
  onError: (e: unknown) => void;
};

function FileInput({ field, value, onChange, uploadUrl, savedUrl, onBusy, onError }: InputProps) {
  const [uploading, setUploading] = useState(false);
  const [picked, setPicked] = useState<{ path: string; file: File }>();
  const path = typeof value === 'string' ? value : '';
  // A new upload isn't on the record yet, so preview the file that was picked.
  const source = picked?.path === path ? picked.file : savedUrl;

  const pick = (file: File) => {
    setUploading(true);
    onBusy?.(true);
    upload(uploadUrl, file)
      .then((path) => {
        setPicked({ path, file });
        onChange(path);
      })
      .catch(onError)
      .finally(() => {
        setUploading(false);
        onBusy?.(false);
      });
  };

  return (
    <div className="flex flex-wrap items-center gap-3 py-1 text-sm">
      {source && imageType(path) && <Picture source={source} path={path} />}
      {path && <span className="font-medium">{fileName(path)}</span>}
      <input
        id={field.key}
        type="file"
        className="text-slate-500 file:mr-3 file:cursor-pointer file:rounded-md file:border file:border-slate-300 file:bg-white file:px-3 file:py-1.5 file:text-sm file:font-medium file:text-slate-700 hover:file:bg-slate-50"
        disabled={uploading}
        onChange={(e) => e.target.files?.[0] && pick(e.target.files[0])}
      />
      {uploading && <span className="text-slate-400">{t('form.uploading')}</span>}
      {path && !field.required && (
        <button type="button" className="cursor-pointer text-red-600 hover:underline" onClick={() => onChange(null)}>
          {t('form.remove_file')}
        </button>
      )}
    </div>
  );
}

function BelongsTo({ field, value, onChange, choicesUrl, onError }: InputProps) {
  return (
    <RecordSelect
      id={field.key}
      url={choicesUrl}
      value={String(value ?? '')}
      onChange={onChange}
      none={t('form.choose')}
      className="input"
      onError={onError}
    />
  );
}

/** One checkbox per record that can be linked, with a search when there are many. */
function ManyToMany({ field, value, onChange, choicesUrl, onError }: InputProps) {
  const { first, searchable } = useChoices(choicesUrl, onError);
  const [text, setText] = useState('');
  const matches = useMatches(choicesUrl, text, onError);
  const chosen = Array.isArray(value) ? (value as Id[]) : [];
  const name = useNamed(choicesUrl, first ? chosen.map(String) : [], [...(first ?? []), ...(matches ?? [])], onError);

  if (!first) return <p className="py-2 text-sm text-slate-400">{t('app.loading')}</p>;
  const offered = (searchable ? (matches ?? first) : first).map((c) => c.id);
  // What's ticked stays in sight, so saving never drops it unseen.
  const pinned = searchable ? chosen : chosen.filter((id) => !offered.includes(id));
  const ids = [...pinned, ...offered.filter((id) => !pinned.includes(id))];
  if (ids.length === 0 && !searchable) return <p className="py-2 text-sm text-slate-400">{t('list.empty')}</p>;
  return (
    <div className="space-y-2">
      {searchable && (
        <input
          type="search"
          className="input"
          aria-label={`${field.label}: ${t('form.type_to_search')}`}
          placeholder={t('form.type_to_search')}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && e.preventDefault()}
        />
      )}
      <fieldset id={field.key} className="max-h-48 space-y-1 overflow-y-auto rounded-md border border-slate-300 bg-white p-3 text-sm">
        {ids.map((id) => (
          <label key={id} className="flex items-center gap-2">
            <input
              type="checkbox"
              className="size-4 accent-indigo-600"
              checked={chosen.includes(id)}
              onChange={(e) => onChange(e.target.checked ? [...chosen, id] : chosen.filter((other) => other !== id))}
            />
            {name(String(id))}
          </label>
        ))}
        {matches?.length === 0 && <p className="text-slate-400">{t('form.no_matches')}</p>}
      </fieldset>
    </div>
  );
}

export function Input(props: InputProps) {
  const { field, value, onChange } = props;
  const edit = componentFor(field)?.edit;
  // Drawn once, so call whatever `onChange` is current by then.
  const latest = useRef(onChange);
  latest.current = onChange;
  if (!edit) return <BuiltIn {...props} />;
  return (
    <Custom
      redraw={field.key}
      draw={(el) => edit(el, value, (v) => latest.current(v), { field })}
      fallback={<BuiltIn {...props} />}
    />
  );
}

function BuiltIn(props: InputProps) {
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
    case 'many_to_many':
      return <ManyToMany {...props} />;
    case 'file':
      return <FileInput {...props} />;
    case 'rich_text':
      return (
        <Suspense fallback={<p className="py-2 text-sm text-slate-400">{t('app.loading')}</p>}>
          <RichEditor
            id={field.key}
            value={text}
            onChange={onChange}
            uploadUrl={field.pictures ? props.uploadUrl : undefined}
            onBusy={props.onBusy}
            onError={props.onError}
          />
        </Suspense>
      );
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
