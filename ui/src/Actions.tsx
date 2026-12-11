import { useState } from 'react';
import { type CustomAction, endpoint, request, type Resource } from './api';
import { t } from './i18n';

type Props = {
  resource: Resource;
  /** The records to run on. */
  ids: number[];
  /** Called after a successful run, with the message to show. */
  onDone: (message: string) => void;
  onError: (e: unknown) => void;
};

/** One button per custom action. */
export default function Actions({ resource, ids, onDone, onError }: Props) {
  const [running, setRunning] = useState(false);

  const run = (action: CustomAction) => {
    const question = t('list.confirm_action', { action: action.label, count: ids.length });
    if (action.confirm && !window.confirm(question)) return;
    setRunning(true);
    request<{ message: string }>(`${endpoint(resource)}/actions/${action.key}`, 'POST', { ids })
      .then(({ message }) => onDone(message))
      .catch(onError)
      .finally(() => setRunning(false));
  };

  return (
    <>
      {resource.actions.map((a) => (
        <button key={a.key} type="button" className="btn" disabled={running || ids.length === 0} onClick={() => run(a)}>
          {a.label}
        </button>
      ))}
    </>
  );
}
