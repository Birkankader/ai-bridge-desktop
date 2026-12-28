import { useEffect, useRef, useState, type FormEvent } from 'react';
import { TrashIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Dialog } from '@/components/Dialog';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import type { ProjectCommand, ProjectCommandsAnswer } from './projectCommands';

const FIELD = 'mt-1 w-full rounded-lg border border-border-control bg-surface-overlay px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary';

/** Add a command of the user's own to this project, or delete one. Saved as it is done. */
export function CommandsDialog({ workingDir, onClose }: { workingDir: string; onClose: () => void }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const nameRef = useRef<HTMLInputElement>(null);
  const [commands, setCommands] = useState<ProjectCommand[]>([]);
  const [name, setName] = useState('');
  const [command, setCommand] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    void send<ProjectCommandsAnswer>(MessageType.GET_PROJECT_COMMANDS, { workingDir })
      .then((answer) => { if (live) setCommands(answer?.commands ?? []); })
      .catch(() => { if (live) setError(t('commands.loadFailed')); });
    return () => { live = false; };
  }, [send, t, workingDir]);

  /** Answers whether the core kept the change. */
  const change = async (type: MessageType, payload: Record<string, unknown>): Promise<boolean> => {
    if (busy) return false;
    setBusy(true);
    setError('');
    try {
      const answer = await send<ProjectCommandsAnswer>(type, { workingDir, ...payload });
      if (answer?.status !== 'ok') throw new Error(answer?.error);
      setCommands(answer.commands ?? []);
      return true;
    } catch (caught) {
      const reason = caught instanceof Error ? caught.message : '';
      setError([t('commands.saveFailed'), reason].filter(Boolean).join(' '));
      return false;
    } finally {
      setBusy(false);
    }
  };
  const add = async (event: FormEvent) => {
    event.preventDefault();
    if (!name.trim() || !command.trim()) return;
    if (await change(MessageType.ADD_PROJECT_COMMAND, { name, command })) onClose();
  };

  return (
    <Dialog
      label={t('commands.dialog')}
      onClose={onClose}
      initialFocus={nameRef}
      className="flex w-full max-w-md flex-col overflow-hidden rounded-[14px] border border-border-default bg-surface-raised shadow-lg"
    >
      <form onSubmit={(event) => { void add(event); }} className="flex min-h-0 flex-col">
        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-5 pb-4 pt-5">
          <h2 className="text-base font-semibold text-text-primary">{t('commands.dialog')}</h2>
          {commands.length > 0 && (
            <ul className="space-y-1">
              {commands.map((entry) => (
                <li key={entry.id} className="flex items-center gap-2 rounded-lg border border-border-subtle py-1 pe-1 ps-3 text-sm">
                  <span className="shrink-0 text-text-primary">{entry.name}</span>
                  <code className="min-w-0 flex-1 truncate text-end text-caption text-text-tertiary" title={entry.command}>{entry.command}</code>
                  <button
                    type="button"
                    disabled={busy}
                    className={ICON_BUTTON_CLASS}
                    aria-label={t('commands.deleteNamed', { name: entry.name })}
                    title={t('commands.deleteNamed', { name: entry.name })}
                    onClick={() => { void change(MessageType.DELETE_PROJECT_COMMAND, { id: entry.id }); }}
                  >
                    <TrashIcon className="h-4 w-4" aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          )}
          <label className="block text-label text-text-secondary">
            {t('commands.name')}
            <input ref={nameRef} type="text" value={name} maxLength={80} className={FIELD}
              placeholder={t('commands.namePlaceholder')} onChange={(event) => setName(event.target.value)} />
          </label>
          <label className="block text-label text-text-secondary">
            {t('commands.command')}
            <input type="text" value={command} maxLength={2000} spellCheck={false} autoComplete="off" dir="ltr" className={`${FIELD} font-mono`}
              placeholder="npm run test" onChange={(event) => setCommand(event.target.value)} />
          </label>
          <p className="text-label text-text-tertiary">{t('commands.runsAsYou')}</p>
          {error && <p role="alert" className="text-label text-state-error-fg">{error}</p>}
        </div>
        <footer className="flex shrink-0 justify-end gap-2 border-t border-border-subtle px-5 py-3">
          <Button variant="quiet" size="lg" onClick={onClose}>{t('commands.close')}</Button>
          <Button variant="primary" size="lg" type="submit" disabled={busy || !name.trim() || !command.trim()}>{t('commands.save')}</Button>
        </footer>
      </form>
    </Dialog>
  );
}
