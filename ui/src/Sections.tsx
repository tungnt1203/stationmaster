import { type ReactNode, useEffect, useState } from 'react';
import type { Field, Resource } from './api';

type Props = {
  resource: Resource;
  /** The fields this page shows. */
  fields: Field[];
  render: (fields: Field[]) => ReactNode;
  /** Messages per field; the tab holding the first one is opened. */
  errors?: Record<string, string>;
};

/** Fields without a section first, then panels, then one bar of tabs. */
export default function Sections({ resource, fields, render, errors = {} }: Props) {
  const groups = resource.sections
    .map((section, index) => ({ ...section, index, fields: fields.filter((f) => f.section === index) }))
    .filter((g) => g.fields.length > 0);
  const loose = fields.filter((f) => f.section === null);
  const panels = groups.filter((g) => !g.tab);
  const tabs = groups.filter((g) => g.tab);
  const [chosen, setChosen] = useState<number>();
  const open = tabs.find((g) => g.index === chosen) ?? tabs[0];
  const failed = (list: Field[]) => list.some((f) => errors[f.key]);

  // Don't leave a message hidden behind another tab.
  useEffect(() => {
    if (open && failed(open.fields)) return;
    const first = tabs.find((g) => failed(g.fields));
    if (first) setChosen(first.index);
  }, [errors]);

  return (
    <div className="space-y-6">
      {loose.length > 0 && <div className="card">{render(loose)}</div>}
      {panels.map((g) => (
        <section key={g.index}>
          <h2 className="mb-2 text-lg font-semibold">{g.label}</h2>
          <div className="card">{render(g.fields)}</div>
        </section>
      ))}
      {open && (
        <div>
          <div role="tablist" className="mb-2 flex flex-wrap gap-1 border-b border-slate-200">
            {tabs.map((g) => (
              <button
                key={g.index}
                type="button"
                role="tab"
                aria-selected={g === open}
                onClick={() => setChosen(g.index)}
                className={`-mb-px cursor-pointer border-b-2 px-3 py-2 text-sm font-medium ${
                  g === open ? 'border-indigo-600 text-indigo-700' : 'border-transparent text-slate-500 hover:text-slate-800'
                }`}
              >
                {g.label}
                {failed(g.fields) && <span className="ml-1 text-red-600">•</span>}
              </button>
            ))}
          </div>
          {/* All stay on the page, so inputs keep their state. */}
          {tabs.map((g) => (
            <div key={g.index} role="tabpanel" hidden={g !== open}>
              <div className="card">{render(g.fields)}</div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
