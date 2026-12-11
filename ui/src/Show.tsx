import { useEffect, useState } from 'react';
import Actions from './Actions';
import { endpoint, request, type Resource, type Row, titleOf } from './api';
import { Value } from './fields';
import History from './History';
import { t } from './i18n';
import List from './List';
import { listPage } from './listUrl';
import Notice from './Notice';
import Sections from './Sections';
import TrashButtons from './TrashButtons';

type Props = { resource: Resource; resources: Resource[]; id: string; onError: (e: unknown) => void };

export default function Show({ resource, resources, id, onError }: Props) {
  const [row, setRow] = useState<Row>();
  const [notice, setNotice] = useState('');
  const base = `#/${resource.name}`;
  // Nothing is offered until it's known what this record allows.
  const can = row && (row._can ?? resource.can);

  const load = () => {
    request<Row>(endpoint(resource, id)).then(setRow).catch(onError);
  };
  useEffect(load, []);

  const done = (message: string) => {
    setNotice(message);
    load();
  };

  const remove = () => {
    const question = resource.trash ? 'list.confirm_trash' : 'list.confirm_delete';
    if (!window.confirm(t(question, { id }))) return;
    request(endpoint(resource, id), 'DELETE')
      .then(() => {
        location.hash = listPage(resource.name);
      })
      .catch(onError);
  };

  return (
    <>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-4">
        <h1 className="text-2xl font-semibold">{titleOf(resource, id, row)}</h1>
        <div className="flex flex-wrap gap-2">
          <a href={listPage(resource.name)} className="btn">{t('actions.back')}</a>
          {row?._trashed ? (
            <TrashButtons
              resource={resource}
              ids={[row.id]}
              can={row._can ?? { restore: resource.can.update, delete: resource.can.delete }}
              onDone={(gone) => {
                if (gone) location.hash = listPage(resource.name);
                else load();
              }}
              onError={onError}
            />
          ) : (
            <>
              {row && <Actions resource={resource} ids={[row.id]} only={row._can?.actions} onDone={done} onError={onError} />}
              {can?.delete && (
                <button type="button" className="btn-danger" onClick={remove}>{t('actions.delete')}</button>
              )}
              {can?.update && <a href={`${base}/${id}/edit`} className="btn-primary">{t('actions.edit')}</a>}
            </>
          )}
        </div>
      </div>
      <Notice message={notice} />
      {row?._trashed && (
        <p className="mb-4 rounded-md border border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-900">
          {t('list.in_trash')}
        </p>
      )}
      {row && (
        <Sections
          resource={resource}
          fields={resource.fields.filter((f) => f.on_show)}
          render={(fields) => (
            <dl className="divide-y divide-slate-100">
              {fields.map((f) => (
                <div key={f.key} className="gap-4 px-6 py-4 text-sm sm:grid sm:grid-cols-4">
                  <dt className="font-medium text-slate-500">{f.label}</dt>
                  <dd className="sm:col-span-3"><Value field={f} row={row} recordUrl={endpoint(resource, id)} large /></dd>
                </div>
              ))}
            </dl>
          )}
        />
      )}
      {row && resource.history && <History resource={resource} id={id} version={row} onError={onError} />}
      {row &&
        resource.has_many.map(({ resource: name, key }) => {
          const child = resources.find((r) => r.name === name);
          return (
            child && (
              <section key={`${name}.${key}`} className="mt-8">
                <List
                  resource={child}
                  related={{ url: `${endpoint(resource, id)}/has_many/${name}/${key}`, key, from: resource.name, id }}
                  onError={onError}
                />
              </section>
            )
          );
        })}
    </>
  );
}
