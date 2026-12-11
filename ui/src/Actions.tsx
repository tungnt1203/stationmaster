import { useState } from 'react';
import ActionForm from './ActionForm';
import { type CustomAction, endpoint, request, type Resource, type Id } from './api';
import { t } from './i18n';

type Props = {
  resource: Resource;
  /** The records to run on. */
  ids: Id[];
  /** The keys of the actions to offer; all of them if not given. */
  only?: string[];
  /** Called after a successful run, with the message to show. */
  onDone: (message: string) => void;
  onError: (e: unknown) => void;
};

/** One button per custom action. Those that ask for input open a form. */
export default function Actions({ resource, ids, only, onDone, onError }: Props) {
  const [running, setRunning] = useState(false);
  const [asking, setAsking] = useState<CustomAction>();

  /** Rejects if the run fails, so a form can show what was wrong. */
  const run = (action: CustomAction, input: Record<string, unknown>) => {
    const question = t('list.confirm_action', { action: action.label, count: ids.length });
    if (action.confirm && !window.confirm(question)) return Promise.resolve();
    setRunning(true);
    return request<{ message: string }>(`${endpoint(resource)}/actions/${action.key}`, 'POST', { ids, input })
      .then(({ message }) => {
        setAsking(undefined);
        onDone(message);
      })
      .finally(() => setRunning(false));
  };

  return (
    <>
      {resource.actions.filter((a) => !only || only.includes(a.key)).map((a) => (
        <button
          key={a.key}
          type="button"
          className="btn"
          disabled={running || ids.length === 0}
          onClick={() => (a.fields.length > 0 ? setAsking(a) : run(a, {}).catch(onError))}
        >
          {a.label}
        </button>
      ))}
      {asking && ids.length > 0 && (
        <ActionForm
          key={asking.key}
          action={asking}
          running={running}
          onRun={(input) => run(asking, input)}
          onCancel={() => setAsking(undefined)}
          onError={onError}
        />
      )}
    </>
  );
}
