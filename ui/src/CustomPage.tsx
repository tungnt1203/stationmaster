import { useEffect, useRef, useState } from 'react';
import { type Page, request } from './api';
import { t } from './i18n';

/** A page the app's script draws, from data its server code loads. */
export default function CustomPage({ page, onError }: { page: Page; onError: (e: unknown) => void }) {
  const component = window.stationmaster?.pages[page.key];
  const [params, setParams] = useState<Record<string, string>>({});
  const [loaded, setLoaded] = useState<{ data: unknown }>();
  const [failed, setFailed] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    // A slower, older response must not overwrite a newer one.
    let stale = false;
    request<{ data: unknown }>(`/admin/api/pages/${page.key}?${new URLSearchParams(params)}`)
      .then((next) => {
        if (!stale) setLoaded(next);
      })
      .catch(onError);
    return () => {
      stale = true;
    };
  }, [params]);

  useEffect(() => {
    const el = ref.current;
    if (!el || !loaded || !component) return;
    let leave: void | (() => void);
    try {
      leave = component.render(el, loaded.data, { reload: (next = {}) => setParams({ ...next }) });
    } catch (error) {
      console.error(error);
      setFailed(true);
    }
    return () => {
      leave?.();
      el.replaceChildren();
    };
  }, [loaded]);

  return (
    <>
      <h1 className="mb-4 text-2xl font-semibold">{page.label}</h1>
      {!component && <p className="text-slate-500">{t('app.page_not_drawn')}</p>}
      {failed && <p className="text-red-600">{t('errors.page_failed')}</p>}
      <div ref={ref} />
    </>
  );
}
