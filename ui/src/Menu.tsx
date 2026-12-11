import type { Meta } from './api';
import { t } from './i18n';

type Props = {
  meta: Meta;
  /** The address of what's being looked at; `#/` is the dashboard. */
  current?: string;
};

const link =
  'flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-slate-600 hover:bg-slate-100 aria-[current=page]:bg-indigo-50 aria-[current=page]:font-medium aria-[current=page]:text-indigo-700';

type Entry = { href: string; label: string; icon: string | null; group: string | null };

/**
 * What has no group first, resources then pages, then each group in the order
 * it first appears.
 */
function grouped(meta: Meta) {
  const resources: Entry[] = meta.resources.map((r) => ({ ...r, href: `#/${r.name}` }));
  const pages: Entry[] = meta.pages.map((p) => ({ ...p, href: `#/_pages/${p.key}` }));
  const groups = new Map<string, { heading: string; members: Entry[] }>();
  const add = (key: string, heading: string, entry: Entry) => {
    const group = groups.get(key) ?? { heading, members: [] };
    group.members.push(entry);
    groups.set(key, group);
  };
  for (const r of resources.filter((r) => !r.group)) add('resources', t('app.resources'), r);
  for (const p of pages.filter((p) => !p.group)) add('pages', t('app.pages'), p);
  for (const e of [...resources, ...pages]) if (e.group) add(`group:${e.group}`, e.group, e);
  return [...groups];
}

export default function Menu({ meta, current }: Props) {
  const here = (href: string) => (href === current ? 'page' : undefined);
  return (
    <nav className="flex flex-col gap-4">
      {meta.dashboard && (
        <a href="#/" aria-current={here('#/')} className={link}>
          {t('app.dashboard')}
        </a>
      )}
      {grouped(meta).map(([key, { heading, members }]) => (
        <div key={key} className="flex flex-col gap-1">
          <p className="mb-1 px-2 text-xs font-semibold uppercase tracking-wide text-slate-400">{heading}</p>
          {members.map((e) => (
            <a key={e.href} href={e.href} aria-current={here(e.href)} className={link}>
              {e.icon && <span aria-hidden="true">{e.icon}</span>}
              {e.label}
            </a>
          ))}
        </div>
      ))}
    </nav>
  );
}
