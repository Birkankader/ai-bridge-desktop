import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeCommandList } from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';

/**
 * The user's own `/commands`, listed from `~/.ai-bridge/commands`. Read-only here: a command is
 * created by putting a Markdown file in that folder, and the folder can be opened from this page.
 * Global only, so no repository text can become a command the user trusts.
 */
export function CommandsPanel() {
  const { t } = useTranslation(['settings', 'commandPalette']);
  const { send, isConnected } = useBridge();
  const [list, setList] = useState<NativeCommandList | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setList(await send<NativeCommandList>(MessageType.GET_NATIVE_COMMANDS, {}));
      setError('');
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  const openFolder = async () => {
    setBusy(true);
    setError('');
    try {
      await send(MessageType.OPEN_NATIVE_COMMANDS_FOLDER, {});
      await load();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  };

  const commands = list?.commands ?? [];
  return (
    <SettingSection
      title={t('commands.title')}
      description={t('commands.description')}
      titleAction={<button type="button" disabled={!isConnected || busy} onClick={() => { void openFolder(); }}
        className={`rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 ${FOCUS}`}>
        {t('commands.openFolder')}
      </button>}
    >
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {!isConnected ? null : commands.length === 0
        ? <p className="py-2 text-sm text-text-secondary">{t('commands.empty')}</p>
        : <ul className="m-0 list-none divide-y divide-border-default p-0">
          {commands.map(command => (
            <li key={command.name} className="flex flex-wrap items-baseline justify-between gap-2 py-3">
              <span dir="ltr" className="min-w-0 basis-40 break-all font-mono text-sm text-text-primary">
                /{command.name}
              </span>
              <span className="min-w-0 flex-1 basis-48 break-words text-sm text-text-secondary">
                {command.problem
                  ? <span className="text-state-warning-fg">{t(`commandPalette:customCommands.problem.${command.problem}`)}</span>
                  : command.description}
              </span>
            </li>
          ))}
        </ul>}
    </SettingSection>
  );
}
