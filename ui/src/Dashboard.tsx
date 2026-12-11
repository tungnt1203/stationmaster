import { useEffect, useState } from 'react';
import { type Bar, type Card, request } from './api';
import { locale, t } from './i18n';

const format = (value: unknown) => (typeof value === 'number' ? value.toLocaleString(locale()) : String(value ?? '—'));

/** One series, so one colour and no legend; each bar carries its number. */
function Bars({ bars }: { bars: Bar[] }) {
  const largest = Math.max(...bars.map((b) => b.value), 0);
  if (bars.length === 0) return <p className="mt-2 text-sm text-slate-400">{t('list.empty')}</p>;
  return (
    <ul className="mt-3 space-y-2 text-sm">
      {bars.map((b, i) => (
        <li key={i} title={`${b.label}: ${format(b.value)}`} className="grid grid-cols-[7rem_1fr_auto] items-center gap-3 rounded hover:bg-slate-50">
          <span className="truncate text-slate-500">{b.label}</span>
          <span className="h-3">
            <span
              className="block h-full rounded-r bg-indigo-600"
              style={{ width: `${largest > 0 ? (Math.max(b.value, 0) / largest) * 100 : 0}%` }}
            />
          </span>
          <span className="tabular-nums text-slate-700">{format(b.value)}</span>
        </li>
      ))}
    </ul>
  );
}

export default function Dashboard({ onError }: { onError: (e: unknown) => void }) {
  const [cards, setCards] = useState<Card[]>();

  useEffect(() => {
    request<{ cards: Card[] }>('/admin/api/dashboard')
      .then((d) => setCards(d.cards))
      .catch(onError);
  }, []);

  return (
    <>
      <h1 className="mb-4 text-2xl font-semibold">{t('app.dashboard')}</h1>
      {!cards && <p className="text-slate-500">{t('app.loading')}</p>}
      <div className="grid items-start gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {cards?.map((c) => (
          // A chart needs more room than a number.
          <section key={c.key} className={`card p-5 ${c.data?.bars ? 'sm:col-span-2' : ''}`}>
            <h2 className="text-sm font-medium text-slate-500">{c.label}</h2>
            {c.error && <p role="alert" className="mt-2 text-sm text-red-600">{c.error}</p>}
            {c.data?.bars && <Bars bars={c.data.bars} />}
            {c.data && !c.data.bars && <p className="mt-2 text-3xl font-semibold">{format(c.data.value)}</p>}
          </section>
        ))}
      </div>
    </>
  );
}
