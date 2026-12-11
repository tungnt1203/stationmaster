import { type KeyboardEvent, useEffect, useState } from 'react';
import { type Choice } from './api';
import { nameOf, useChoices, useMatches, useNamed } from './choices';
import { t } from './i18n';

type Props = {
  id?: string;
  /** Where the choices come from. */
  url: string;
  value: string;
  onChange: (value: string) => void;
  /** What choosing nothing is called. */
  none: string;
  className: string;
  label?: string;
  onError: (e: unknown) => void;
};

/**
 * Picks one record: a plain dropdown while they all fit in one, else a box to
 * type in.
 */
export default function RecordSelect(props: Props) {
  const { id, url, value, onChange, none, className, label, onError } = props;
  const { first, searchable } = useChoices(url, onError);
  if (searchable) return <Search {...props} first={first!} />;
  return (
    <select
      id={id}
      name={id}
      aria-label={label}
      className={className}
      disabled={!first}
      value={value}
      onChange={(e) => onChange(e.target.value)}
    >
      <option value="">{none}</option>
      {/* Keep the saved value selectable even if it isn't in the list. */}
      {value && !first?.some((c) => String(c.id) === value) && <option value={value}>#{value}</option>}
      {first?.map((c) => (
        <option key={c.id} value={c.id}>{nameOf(c)}</option>
      ))}
    </select>
  );
}

function Search({ id, url, value, onChange, none, className, label, onError, first }: Props & { first: Choice[] }) {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState('');
  const [at, setAt] = useState(0);
  const matches = useMatches(url, text, onError);
  const [picked, setPicked] = useState<Choice[]>([]);
  const name = useNamed(url, value ? [value] : [], [...picked, ...first], onError);
  const list = `${id ?? url}-choices`;

  const options = [{ value: '', label: none }, ...(matches ?? []).map((c) => ({ value: String(c.id), label: nameOf(c) }))];
  // With something typed, Enter takes the first match rather than "nothing".
  useEffect(() => setAt(text && matches?.length ? 1 : 0), [matches]);
  useEffect(() => {
    document.getElementById(`${list}-${at}`)?.scrollIntoView({ block: 'nearest' });
  }, [at]);

  const close = () => {
    setOpen(false);
    setText('');
  };
  const choose = (chosen: string) => {
    const choice = matches?.find((c) => String(c.id) === chosen);
    if (choice) setPicked([choice]);
    onChange(chosen);
    close();
  };

  const key = (event: KeyboardEvent) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (!open) return setOpen(true);
      const step = event.key === 'ArrowDown' ? 1 : -1;
      setAt((now) => Math.min(Math.max(now + step, 0), options.length - 1));
    } else if (event.key === 'Enter' && open) {
      // Choose, without sending the form.
      event.preventDefault();
      if (options[at]) choose(options[at].value);
    } else if (event.key === 'Escape' && open) {
      event.preventDefault();
      close();
    }
  };

  return (
    <div className="relative">
      <input
        id={id}
        role="combobox"
        aria-label={label}
        aria-expanded={open}
        aria-controls={list}
        aria-activedescendant={open ? `${list}-${at}` : undefined}
        aria-autocomplete="list"
        autoComplete="off"
        className={className}
        // Closed, it shows what's chosen; open, what's being typed.
        value={open ? text : value ? name(value) : ''}
        placeholder={open ? t('form.type_to_search') : none}
        onFocus={() => setOpen(true)}
        onClick={() => setOpen(true)}
        onBlur={close}
        onChange={(e) => {
          setText(e.target.value);
          setOpen(true);
        }}
        onKeyDown={key}
      />
      {open && (
        <ul
          id={list}
          role="listbox"
          className="absolute z-10 mt-1 max-h-64 w-full min-w-56 overflow-y-auto rounded-md border border-slate-200 bg-white py-1 text-sm shadow-lg"
        >
          {options.map((o, i) => (
            <li
              key={o.value}
              id={`${list}-${i}`}
              role="option"
              aria-selected={o.value === value}
              className={`cursor-pointer px-3 py-1.5 ${i === at ? 'bg-indigo-50 text-indigo-700' : 'text-slate-700'}`}
              // Before the input loses focus and closes the list.
              onMouseDown={(e) => {
                e.preventDefault();
                choose(o.value);
              }}
              onMouseEnter={() => setAt(i)}
            >
              {o.label}
            </li>
          ))}
          {matches?.length === 0 && <li className="px-3 py-1.5 text-slate-400">{t('form.no_matches')}</li>}
        </ul>
      )}
    </div>
  );
}
