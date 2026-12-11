import { useState } from 'react';
import { endpoint, type Id, request, type Resource } from './api';
import { t } from './i18n';

type Props = {
  resource: Resource;
  /** The records in the trash to act on. */
  ids: Id[];
  /** What this user may do with them. */
  can: { restore?: boolean; delete: boolean };
  /** Called when done, whether or not every record could be. */
  onDone: (gone: boolean) => void;
  onError: (e: unknown) => void;
};

/** Restore, and delete forever. */
export default function TrashButtons({ resource, ids, can, onDone, onError }: Props) {
  const [running, setRunning] = useState(false);

  const run = async (gone: boolean) => {
    const one = ids.length === 1;
    const question = gone
      ? t(one ? 'list.confirm_forever' : 'list.confirm_forever_selected', { id: ids[0], count: ids.length })
      : one
        ? ''
        : t('list.confirm_restore_selected', { count: ids.length });
    if (question && !window.confirm(question)) return;
    setRunning(true);
    let failed: unknown;
    // One at a time, going on past those that can't be.
    for (const id of ids) {
      await (gone
        ? request(`${endpoint(resource, id)}?forever=1`, 'DELETE')
        : request(`${endpoint(resource, id)}/restore`, 'POST')
      ).catch((e) => (failed ??= e));
    }
    setRunning(false);
    onDone(gone);
    if (failed) onError(failed);
  };

  return (
    <>
      {can.restore && (
        <button type="button" className="btn" disabled={running || ids.length === 0} onClick={() => run(false)}>
          {t('actions.restore')}
        </button>
      )}
      {can.delete && (
        <button type="button" className="btn-danger" disabled={running || ids.length === 0} onClick={() => run(true)}>
          {t('actions.delete_forever')}
        </button>
      )}
    </>
  );
}
