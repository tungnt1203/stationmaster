import { type KeyboardEvent, useEffect, useState } from 'react';
import { type Id, request, shortId } from './api';
import { t } from './i18n';

type Group = {
  resource: string;
  label: string;
  results: { id: Id; title: string | null }[];
  /** Whether the resource's own list has more. */
  more: boolean;
};

const mac = navigator.platform.startsWith('Mac');

/** A button in the menu, and the box it opens to search every resource. */
export default function GlobalSearch({ onError }: { onError: (e: unknown) => void }) {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    const key = (e: globalThis.KeyboardEvent) => {
      // The text editor has its own use for this shortcut, and gets it first.
      if (e.defaultPrevented || !(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== 'k') return;
      e.preventDefault();
      setOpen((now) => !now);
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, []);

  return (
    <>
      <button type="button" className="btn mb-4 w-full justify-between text-slate-500" onClick={() => setOpen(true)}>
        {t('search.open')}
        <kbd className="rounded border border-slate-200 px-1 text-xs text-slate-400">{mac ? '⌘K' : 'Ctrl K'}</kbd>
      </button>
      {open && <Panel onClose={() => setOpen(false)} onError={onError} />}
    </>
  );
}

function Panel({ onClose, onError }: { onClose: () => void; onError: (e: unknown) => void }) {
  const [text, setText] = useState('');
  const [found, setFound] = useState<{ for: string; groups: Group[] }>();
  const [at, setAt] = useState(0);
  const wanted = text.trim();

  useEffect(() => {
    if (!wanted) return setFound(undefined);
    // A slower, older response must not overwrite a newer one.
    let stale = false;
    const timer = setTimeout(() => {
      request<Group[]>(`/admin/api/search?${new URLSearchParams({ q: wanted })}`)
        .then((groups) => {
          if (stale) return;
          setFound({ for: wanted, groups });
          setAt(0);
        })
        .catch(onError);
    }, 200);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [wanted]);

  // Every line that leads somewhere, in the order they're shown.
  const links = (found?.groups ?? []).flatMap((g) => [
    ...g.results.map((r) => `#/${g.resource}/${r.id}`),
    ...(g.more ? [`#/${g.resource}?${new URLSearchParams({ q: found!.for })}`] : []),
  ]);

  useEffect(() => {
    document.getElementById(`found-${at}`)?.scrollIntoView({ block: 'nearest' });
  }, [at]);

  const go = (link: string) => {
    onClose();
    location.hash = link;
  };

  const key = (event: KeyboardEvent) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      setAt((now) => Math.min(Math.max(now + step, 0), links.length - 1));
    } else if (event.key === 'Enter' && links[at]) {
      event.preventDefault();
      go(links[at]);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    }
  };

  let line = 0;
  const item = (content: React.ReactNode) => {
    const i = line++;
    return (
      <li
        key={links[i]}
        id={`found-${i}`}
        role="option"
        aria-selected={i === at}
        className={`cursor-pointer px-4 py-2 ${i === at ? 'bg-indigo-50 text-indigo-700' : 'text-slate-700'}`}
        onClick={() => go(links[i])}
        onMouseEnter={() => setAt(i)}
      >
        {content}
      </li>
    );
  };

  return (
    <div className="fixed inset-0 z-20 bg-slate-900/40 p-4 pt-[10vh]" onClick={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t('search.open')}
        className="mx-auto max-w-xl overflow-hidden rounded-lg bg-white shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        <input
          autoFocus
          role="combobox"
          aria-expanded={links.length > 0}
          aria-controls="found"
          aria-activedescendant={links.length > 0 ? `found-${at}` : undefined}
          autoComplete="off"
          className="w-full border-b border-slate-200 px-4 py-3 outline-none"
          placeholder={t('search.placeholder')}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={key}
        />
        <ul id="found" role="listbox" className="max-h-[60vh] overflow-y-auto text-sm">
          {found?.groups.map((g) => (
            <li key={g.resource} role="presentation">
              <p className="px-4 pb-1 pt-3 text-xs font-semibold uppercase tracking-wide text-slate-400">{g.label}</p>
              <ul role="group" aria-label={g.label}>
                {g.results.map((r) =>
                  item(
                    <span className="flex justify-between gap-4">
                      <span className="truncate">{r.title ?? `${g.label} #${shortId(r.id)}`}</span>
                      <span className="shrink-0 text-slate-400">#{shortId(r.id)}</span>
                    </span>,
                  ),
                )}
                {g.more && item(<span className="text-indigo-600">{t('search.more', { resource: g.label })}</span>)}
              </ul>
            </li>
          ))}
        </ul>
        {found && found.groups.length === 0 && <p className="px-4 py-6 text-center text-sm text-slate-500">{t('list.no_match')}</p>}
      </div>
    </div>
  );
}
