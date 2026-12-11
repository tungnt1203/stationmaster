import type { Meta, Resource } from './api';
import { t } from './i18n';

type Props = {
  meta: Meta;
  /** The resource being looked at; `undefined` on the dashboard. */
  current?: string;
};

const link =
  'flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-slate-600 hover:bg-slate-100 aria-[current=page]:bg-indigo-50 aria-[current=page]:font-medium aria-[current=page]:text-indigo-700';

/** Resources without a group first, then each group in the order it first appears. */
function grouped(resources: Resource[]) {
  const groups = new Map<string | null, Resource[]>([[null, []]]);
  for (const r of resources) groups.set(r.group, [...(groups.get(r.group) ?? []), r]);
  return [...groups].filter(([, members]) => members.length > 0);
}

export default function Menu({ meta, current }: Props) {
  return (
    <nav className="flex flex-col gap-4">
      {meta.dashboard && (
        <a href="#/" aria-current={current === undefined ? 'page' : undefined} className={link}>
          {t('app.dashboard')}
        </a>
      )}
      {grouped(meta.resources).map(([group, members]) => (
        <div key={group ?? ''} className="flex flex-col gap-1">
          <p className="mb-1 px-2 text-xs font-semibold uppercase tracking-wide text-slate-400">
            {group ?? t('app.resources')}
          </p>
          {members.map((r) => (
            <a key={r.name} href={`#/${r.name}`} aria-current={r.name === current ? 'page' : undefined} className={link}>
              {r.icon && <span aria-hidden="true">{r.icon}</span>}
              {r.label}
            </a>
          ))}
        </div>
      ))}
    </nav>
  );
}
