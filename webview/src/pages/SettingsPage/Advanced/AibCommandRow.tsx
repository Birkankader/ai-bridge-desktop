import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { isRemotePage } from '@/config/environment';
import { MessageType } from '@/shared';

/** GET_AIB_COMMAND, and the answer of the two that change it. */
interface AibCommand {
  available: boolean;
  installed: boolean;
  /** The folder that goes on PATH (Windows), or the link `~/.local/bin/aib` (elsewhere). */
  location: string | null;
  /** Elsewhere than Windows: the link's folder is not on PATH, which only the shell profile changes. */
  folderMissingFromPath: boolean;
}

const BUTTON = 'rounded-md border border-border-default px-3 py-2 text-sm hover:bg-surface-overlay disabled:opacity-50';

const reason = (caught: unknown) => (caught instanceof Error ? caught.message : String(caught));

/**
 * The `aib` command, the built-in agent from a terminal (`aib -p "…"`, the flags of `claude -p`),
 * put on PATH or taken off it, like an editor's "Install the command in PATH". Only on the computer:
 * a paired device would change the PATH of a machine it is not at.
 */
export function AibCommandRow() {
  const { t } = useTranslation('settings');
  const { send } = useBridgeContext();
  const remote = isRemotePage();
  const [state, setState] = useState<AibCommand | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    if (remote) return;
    let current = true;
    send<AibCommand>(MessageType.GET_AIB_COMMAND, {}).then(
      (next) => current && setState(next),
      (caught) => current && setError(reason(caught)),
    );
    return () => {
      current = false;
    };
  }, [send, remote]);

  const change = async () => {
    if (!state) return;
    setBusy(true);
    setError('');
    try {
      setState(await send<AibCommand>(
        state.installed ? MessageType.UNINSTALL_AIB_COMMAND : MessageType.INSTALL_AIB_COMMAND,
        {},
      ));
    } catch (caught) {
      setError(reason(caught));
    } finally {
      setBusy(false);
    }
  };

  let status = '';
  if (error) status = error;
  else if (state && !state.available) status = t('aibCommand.unavailable');
  else if (state?.installed && state.folderMissingFromPath) status = t('aibCommand.folderMissing', { location: state.location ?? '' });
  else if (state?.installed) status = t('aibCommand.installed', { location: state.location ?? '' });

  return (
    <SettingRow
      label={t('aibCommand.label')}
      description={remote ? t('remote.manageOnComputer') : (
        <>
          {t('aibCommand.description')}
          {status && (
            <span role={error ? 'alert' : undefined} className={`mt-1 block break-all ${error ? 'text-status-error' : ''}`}>
              {status}
            </span>
          )}
        </>
      )}
    >
      <button
        type="button"
        disabled={remote || busy || !state || (!state.available && !state.installed)}
        onClick={() => void change()}
        className={BUTTON}
      >
        {state?.installed ? t('aibCommand.uninstall') : t('aibCommand.install')}
      </button>
    </SettingRow>
  );
}
