import { useEffect, useState } from 'react';
import { type Choice, request, shortId } from './api';

/** The most the server offers at once (`CHOICES` in `resource/relations/mod.rs`). */
const AT_ONCE = 50;

export const nameOf = (choice: Choice) => String(choice.label ?? `#${shortId(choice.id)}`);

/**
 * The newest records a field can point to. `searchable` when there may be more
 * than these, so the user has to type to reach the rest.
 */
export function useChoices(url: string, onError: (e: unknown) => void) {
  const [first, setFirst] = useState<Choice[]>();

  useEffect(() => {
    request<Choice[]>(url).then(setFirst).catch(onError);
  }, [url]);

  return { first, searchable: (first?.length ?? 0) >= AT_ONCE };
}

/** What matches `text`, asked for after a pause in typing. */
export function useMatches(url: string, text: string, onError: (e: unknown) => void) {
  const [matches, setMatches] = useState<Choice[]>();

  useEffect(() => {
    let stale = false;
    const timer = setTimeout(
      () => {
        request<Choice[]>(`${url}?${new URLSearchParams({ q: text })}`)
          .then((found) => !stale && setMatches(found))
          .catch(onError);
      },
      text ? 250 : 0,
    );
    // A slow answer to earlier text mustn't replace a newer one.
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [url, text]);

  return matches;
}

/** The records with these ids, including any too old to be offered. */
export function useNamed(url: string, ids: string[], known: Choice[], onError: (e: unknown) => void) {
  const [named, setNamed] = useState<Choice[]>([]);
  const has = (id: string) => [...named, ...known].some((c) => String(c.id) === id);
  const missing = ids.filter((id) => !has(id)).join(',');

  useEffect(() => {
    if (!missing) return;
    request<Choice[]>(`${url}?${new URLSearchParams({ ids: missing })}`)
      .then((found) => setNamed((all) => [...all, ...found]))
      .catch(onError);
  }, [url, missing]);

  return (id: string) => {
    const found = [...named, ...known].find((c) => String(c.id) === id);
    return found ? nameOf(found) : `#${shortId(id)}`;
  };
}
