import { useEffect, useState } from 'react';
import { ApiError, type Meta, request, session } from './api';
import Form from './Form';
import LocaleSwitcher from './LocaleSwitcher';
import { type Locale, setLocale, t } from './i18n';
import List from './List';
import Login from './Login';
import Show from './Show';

// Routes: #/{resource}, #/{resource}/new, #/{resource}/{id}[/edit]
const readHash = () => location.hash.replace(/^#\/?/, '').split('/');

export default function App() {
  const [loggedIn, setLoggedIn] = useState(() => session.get() !== null);
  const [notice, setNotice] = useState('');
  const [meta, setMeta] = useState<Meta>();
  const [path, setPath] = useState(readHash);
  const [error, setError] = useState('');
  const [ready, setReady] = useState(false);

  useEffect(() => {
    request<Locale>('/admin/api/locale')
      .then((next) => {
        setLocale(next);
        setReady(true);
      })
      .catch((e) => setError(e.message));
  }, []);

  useEffect(() => {
    const onChange = () => {
      setPath(readHash());
      setError('');
    };
    window.addEventListener('hashchange', onChange);
    return () => window.removeEventListener('hashchange', onChange);
  }, []);

  const logout = (reason = '') => {
    session.clear();
    setNotice(reason);
    setMeta(undefined);
    setLoggedIn(false);
  };

  const onError = (e: unknown) => {
    if (e instanceof ApiError && e.status === 401) logout(t('login.expired'));
    else setError((e as Error).message);
  };

  useEffect(() => {
    if (!loggedIn) return;
    request<Meta>('/admin/api/meta')
      .then(setMeta)
      .catch((e) => {
        // Not allowed into the panel at all. Elsewhere a 403 is about one
        // action, and the user stays signed in.
        if (e instanceof ApiError && e.status === 403) logout(e.message);
        else onError(e);
      });
  }, [loggedIn]);

  if (!ready) return <p className="p-6 text-slate-500">{error}</p>;
  if (!loggedIn) return <Login notice={notice} onLogin={() => setLoggedIn(true)} />;
  if (!meta) return <p className="p-6 text-slate-500">{error || t('app.loading')}</p>;

  const [name, second, third] = path;
  const resource = meta.resources.find((r) => r.name === name) ?? meta.resources[0];

  const page = () => {
    if (!resource) return <p>{t('app.no_resources')}</p>;
    // `key` gives each page fresh state when the URL changes.
    const key = `${resource.name}/${second ?? ''}/${third ?? ''}`;
    const props = { key, resource, onError };
    if (second === 'new') return <Form {...props} />;
    if (second && third === 'edit') return <Form {...props} id={second} />;
    if (second) return <Show {...props} resources={meta.resources} id={second} />;
    return <List {...props} />;
  };

  return (
    <div className="min-h-screen md:flex">
      <aside className="flex shrink-0 flex-col border-b border-slate-200 bg-white p-4 md:w-60 md:border-b-0 md:border-r">
        <a href="#/" className="mb-6 flex items-center gap-2 px-2 text-lg font-semibold">
          <span className="grid size-8 place-items-center rounded-lg bg-indigo-600 text-sm text-white">
            {meta.title.charAt(0)}
          </span>
          {meta.title}
        </a>
        <p className="mb-2 px-2 text-xs font-semibold uppercase tracking-wide text-slate-400">{t('app.resources')}</p>
        <nav className="flex flex-col gap-1">
          {meta.resources.map((r) => (
            <a
              key={r.name}
              href={`#/${r.name}`}
              aria-current={r.name === resource?.name ? 'page' : undefined}
              className="rounded-md px-2 py-1.5 text-sm text-slate-600 hover:bg-slate-100 aria-[current=page]:bg-indigo-50 aria-[current=page]:font-medium aria-[current=page]:text-indigo-700"
            >
              {r.label}
            </a>
          ))}
        </nav>
        <div className="mt-4 flex flex-col items-start gap-2 md:mt-auto">
          <LocaleSwitcher />
          <button type="button" className="btn" onClick={() => logout()}>
            {t('actions.sign_out')}
          </button>
        </div>
      </aside>
      <main className="min-w-0 flex-1 p-4 md:p-8">
        <div className="mx-auto max-w-5xl">
          {error && (
            <p role="alert" className="mb-4 rounded-md border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700">
              {error}
            </p>
          )}
          {page()}
        </div>
      </main>
    </div>
  );
}
