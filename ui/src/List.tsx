import { useEffect, useState } from 'react';
import Actions from './Actions';
import BulkEdit from './BulkEdit';
import { download, endpoint, type List as Page, request, type Resource, type Row, type Id, shortId } from './api';
import Filters from './Filters';
import { Value } from './fields';
import { t } from './i18n';
import { readList, writeList } from './listUrl';
import Notice from './Notice';
import Scopes from './Scopes';
import TrashButtons from './TrashButtons';

type Props = {
  resource: Resource;
  onError: (e: unknown) => void;
  /** Set when listing the rows that point at a record, on that record's page. */
  related?: { url: string; key: string; from: string; id: string };
};

export default function List({ resource, onError, related }: Props) {
  const [data, setData] = useState<Page>();
  // A list inside a record's page leaves the address to the record.
  const [start] = useState(() => (related ? new URLSearchParams() : readList()));
  const [search, setSearch] = useState(start.get('q') ?? '');
  const [query, setQuery] = useState({
    q: start.get('q') ?? '',
    page: Number(start.get('page')) || 1,
    sort: start.get('sort') ?? '',
    dir: start.get('dir') ?? 'asc',
    per_page: start.get('per_page') ?? String(resource.per_page),
  });
  const [filters, setFilters] = useState<Record<string, string>>(() =>
    Object.fromEntries(
      [...start].filter(([key]) => key.startsWith('f.')).map(([key, value]) => [key.slice(2), value]),
    ),
  );
  const [scope, setScope] = useState(start.get('scope') ?? '');
  const [trashed, setTrashed] = useState(resource.trash && start.get('trashed') === '1');
  const [version, setVersion] = useState(0);
  const [selected, setSelected] = useState<Id[]>([]);
  const [notice, setNotice] = useState('');

  // The foreign key would repeat the same record on every row.
  const columns = resource.fields.filter((f) => f.on_index && f.key !== related?.key);
  const searchable = resource.fields.some((f) => f.searchable);
  const filterable = resource.fields.filter((f) => f.filterable && f.key !== related?.key);
  const narrowed = scope !== '' || query.q !== '' || Object.values(filters).some(Boolean);
  const base = `#/${resource.name}`;
  // A new related record needs the form to take the foreign key.
  const canAdd =
    !trashed &&
    resource.can.create &&
    (!related || resource.fields.some((f) => f.key === related.key && f.on_form && !f.readonly));
  const newPage = related
    ? `${base}/new?${new URLSearchParams({ [related.key]: related.id, from: related.from })}`
    : `${base}/new`;
  // What can be done with what's in the trash.
  const bin = { restore: resource.can.update, delete: resource.can.delete };
  const bulk = resource.bulk.length > 0;
  const selectable = trashed ? bin.restore || bin.delete : bulk || resource.actions.length > 0;
  const pageIds = data?.rows.map((r) => r.id) ?? [];
  const allSelected = pageIds.length > 0 && pageIds.every((id) => selected.includes(id));

  // Wait for a pause in typing before searching.
  useEffect(() => {
    const timer = setTimeout(
      () => setQuery((c) => (c.q === search ? c : { ...c, q: search, page: 1 })),
      300,
    );
    return () => clearTimeout(timer);
  }, [search]);

  /** What the list is showing, as the API's query parameters. */
  const params = () => {
    const all = new URLSearchParams({ ...query, page: String(query.page) });
    for (const [key, value] of Object.entries(filters)) {
      if (!value) continue;
      const [column, end] = key.split('.');
      const time = resource.fields.some((f) => f.key === column && f.kind === 'datetime');
      // The days picked are the user's own, so send when they start and end.
      const sent = time && end
        ? new Date(`${value}T${end === 'to' ? '23:59:59.999' : '00:00:00'}`).toISOString()
        : value;
      all.set(`f.${key}`, sent);
    }
    if (scope) all.set('scope', scope);
    if (trashed) all.set('trashed', '1');
    return all;
  };

  useEffect(() => {
    if (related) return;
    // Only what differs from how the list starts, to keep the address short.
    const kept = new URLSearchParams();
    if (query.q) kept.set('q', query.q);
    if (query.sort) {
      kept.set('sort', query.sort);
      kept.set('dir', query.dir);
    }
    if (query.page > 1) kept.set('page', String(query.page));
    if (query.per_page !== String(resource.per_page)) kept.set('per_page', query.per_page);
    if (scope) kept.set('scope', scope);
    if (trashed) kept.set('trashed', '1');
    for (const [key, value] of Object.entries(filters)) if (value) kept.set(`f.${key}`, value);
    writeList(resource.name, kept);
  }, [query, filters, scope, trashed]);

  useEffect(() => {
    // A slower, older response must not overwrite a newer one.
    let stale = false;
    request<Page>(`${related?.url ?? endpoint(resource)}?${params()}`)
      .then((next) => {
        if (stale) return;
        if (next.rows.length === 0 && next.page > 1) {
          setQuery((c) => ({ ...c, page: next.total_pages }));
        } else {
          setData(next);
          // Never act on rows that are no longer on screen.
          setSelected((ids) => ids.filter((id) => next.rows.some((r) => r.id === id)));
        }
      })
      .catch(onError);
    return () => {
      stale = true;
    };
  }, [query, filters, scope, trashed, version]);

  // Until a column is clicked, the list is in the resource's own order.
  const sorted = query.sort
    ? { key: query.sort, dir: query.dir }
    : { key: resource.sort.key, dir: resource.sort.descending ? 'desc' : 'asc' };

  const sortBy = (key: string) =>
    setQuery((c) => ({ ...c, page: 1, sort: key, dir: sorted.key === key && sorted.dir === 'asc' ? 'desc' : 'asc' }));

  const filterBy = (key: string, value: string) => {
    setFilters((c) => ({ ...c, [key]: value }));
    setQuery((c) => ({ ...c, page: 1 }));
  };

  const showScope = (key: string) => {
    setScope(key);
    setQuery((c) => ({ ...c, page: 1 }));
  };

  const showTrash = (shown: boolean) => {
    setTrashed(shown);
    setSelected([]);
    setNotice('');
    setData(undefined);
    setQuery((c) => ({ ...c, page: 1 }));
  };

  const toggle = (id: Id) =>
    setSelected((ids) => (ids.includes(id) ? ids.filter((i) => i !== id) : [...ids, id]));

  const done = (message: string) => {
    setNotice(message);
    setSelected([]);
    setVersion((v) => v + 1);
  };

  const remove = (row: Row) => {
    const question = resource.trash ? 'list.confirm_trash' : 'list.confirm_delete';
    if (!window.confirm(t(question, { id: row.id }))) return;
    request(endpoint(resource, row.id), 'DELETE')
      .then(() => setVersion((v) => v + 1))
      .catch(onError);
  };

  const exportCsv = () => {
    download(`${endpoint(resource)}/export?${params()}`, `${resource.name}.csv`).catch(onError);
  };

  return (
    <>
      <div className="mb-4 flex items-center justify-between gap-4">
        {related ? (
          <h2 className="text-lg font-semibold">{resource.label}</h2>
        ) : (
          <h1 className="text-2xl font-semibold">{resource.label}</h1>
        )}
        <div className="flex gap-2">
          {!related && resource.trash && (
            <button
              type="button"
              className={trashed ? 'btn bg-slate-200' : 'btn'}
              aria-pressed={trashed}
              onClick={() => showTrash(!trashed)}
            >
              {t('list.trash')}
            </button>
          )}
          {!related && resource.exportable && (
            <button type="button" className="btn" onClick={exportCsv}>{t('actions.export')}</button>
          )}
          {canAdd && <a href={newPage} className="btn-primary">{t('actions.new')}</a>}
        </div>
      </div>

      <Notice message={notice} />

      <div className="card">
        <Scopes scopes={resource.scopes} current={scope} onChange={showScope} />
        {/* Always there, so picking a row doesn't move the table. */}
        {selectable && (
          <div className="flex flex-wrap items-center gap-3 border-b border-slate-200 p-3 text-sm">
            <span className="text-slate-500">{t('list.selected', { count: selected.length })}</span>
            {trashed ? (
              <TrashButtons resource={resource} ids={selected} can={bin} onDone={() => done('')} onError={onError} />
            ) : (
              <>
                {bulk && <BulkEdit resource={resource} ids={selected} onDone={done} onError={onError} />}
                <Actions resource={resource} ids={selected} onDone={done} onError={onError} />
              </>
            )}
          </div>
        )}
        {(searchable || filterable.length > 0 || resource.filters.length > 0) && (
          <div className="flex flex-wrap items-center gap-3 border-b border-slate-200 p-3">
            {searchable && (
              <input
                className="input max-w-xs"
                type="search"
                aria-label={t('list.search')}
                placeholder={`${t('list.search')}…`}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            )}
            <Filters resource={resource} fields={filterable} values={filters} onChange={filterBy} onError={onError} />
          </div>
        )}
        <div className="overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead className="bg-slate-50 text-xs uppercase tracking-wide text-slate-500">
              <tr>
                {selectable && (
                  <th className="w-10 px-4 py-3">
                    <input
                      type="checkbox"
                      className="size-4 accent-indigo-600"
                      aria-label={t('list.select_all')}
                      checked={allSelected}
                      onChange={() => setSelected(allSelected ? [] : pageIds)}
                    />
                  </th>
                )}
                <th className="px-4 py-3">ID</th>
                {columns.map((f) => (
                  <th key={f.key} className="px-4 py-3">
                    {f.sortable ? (
                      <button type="button" className="cursor-pointer uppercase hover:text-slate-900" onClick={() => sortBy(f.key)}>
                        {f.label} {sorted.key === f.key ? (sorted.dir === 'asc' ? '↑' : '↓') : '↕'}
                      </button>
                    ) : (
                      f.label
                    )}
                  </th>
                ))}
                <th className="px-4 py-3"><span className="sr-only">{t('list.actions')}</span></th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-100">
              {data?.rows.map((row) => (
                <tr key={row.id} className="hover:bg-slate-50">
                  {selectable && (
                    <td className="px-4 py-3">
                      <input
                        type="checkbox"
                        className="size-4 accent-indigo-600"
                        aria-label={t('list.select_row', { id: row.id })}
                        checked={selected.includes(row.id)}
                        onChange={() => toggle(row.id)}
                      />
                    </td>
                  )}
                  <td className="px-4 py-3">
                    <a href={`${base}/${row.id}`} className="font-medium text-indigo-600 hover:underline" title={String(row.id)}>#{shortId(row.id)}</a>
                  </td>
                  {columns.map((f) => (
                    <td key={f.key} className="max-w-xs truncate px-4 py-3">
                      <Value field={f} row={row} recordUrl={endpoint(resource, row.id)} />
                    </td>
                  ))}
                  <td className="whitespace-nowrap px-4 py-3 text-right text-slate-500">
                    <a href={`${base}/${row.id}`} className="px-2 hover:text-indigo-600">{t('actions.view')}</a>
                    {row._trashed ? (
                      <span className="ml-2 inline-flex gap-2">
                        <TrashButtons
                          resource={resource}
                          ids={[row.id]}
                          can={row._can ?? bin}
                          onDone={() => done('')}
                          onError={onError}
                        />
                      </span>
                    ) : (
                      <>
                        {(row._can ?? resource.can).update && (
                          <a href={`${base}/${row.id}/edit`} className="px-2 hover:text-indigo-600">{t('actions.edit')}</a>
                        )}
                        {(row._can ?? resource.can).delete && (
                          <button type="button" className="cursor-pointer px-2 hover:text-red-600" onClick={() => remove(row)}>{t('actions.delete')}</button>
                        )}
                      </>
                    )}
                  </td>
                </tr>
              ))}
              {data?.rows.length === 0 && (
                <tr>
                  <td colSpan={columns.length + (selectable ? 3 : 2)} className="px-4 py-12 text-center text-slate-500">
                    {t(narrowed ? 'list.no_match' : 'list.empty')}
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
        {data && (
          <div className="flex items-center justify-between border-t border-slate-200 px-4 py-3 text-sm text-slate-500">
            <div className="flex items-center gap-3">
              <span>{t('list.count', { count: data.total })}</span>
              {data.total > resource.page_sizes[0] && (
                <select
                  className="input w-auto"
                  aria-label={t('list.page_size')}
                  value={query.per_page}
                  onChange={(e) => setQuery((c) => ({ ...c, page: 1, per_page: e.target.value }))}
                >
                  {resource.page_sizes.map((size) => (
                    <option key={size} value={size}>{t('list.per_page', { count: size })}</option>
                  ))}
                </select>
              )}
            </div>
            <div className="flex items-center gap-2">
              <button type="button" className="btn" disabled={data.page <= 1} onClick={() => setQuery((c) => ({ ...c, page: c.page - 1 }))}>{t('actions.previous')}</button>
              {t('list.page', { page: data.page, total: data.total_pages })}
              <button type="button" className="btn" disabled={data.page >= data.total_pages} onClick={() => setQuery((c) => ({ ...c, page: c.page + 1 }))}>{t('actions.next')}</button>
            </div>
          </div>
        )}
      </div>
    </>
  );
}
