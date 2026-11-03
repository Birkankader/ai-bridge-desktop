import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';

interface CommandRule {
  id: string;
  prefix: string;
  shell: string;
  roots: string[];
  /** A saved rule that is an open launcher stays listed but never matches. */
  active: boolean;
  reason?: string | null;
}

/** A command the core refuses before any card, in every mode and in every project. */
interface DenyRule {
  id: string;
  prefix: string;
}

/** Some handlers report refusal in an ACK; keep that distinct from a list. */
function checked<T>(response: T): T {
  const value = response as T & { status?: string; error?: string };
  if (value?.status === 'error') throw new Error(value.error || 'Permission rules request failed');
  return response;
}

/** The `busy` value while a deny rule is being added: a rule's id is a UUID, so it cannot clash. */
const DENY_ADD = 'add-deny';

/** The last directory of a path, whichever separator it uses. */
function folderName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

/**
 * The global command prefix rules, as the user created them from a command's approval card, and
 * the deny rules, which are added here.
 *
 * An allow rule is read and delete only: it is created where the command it covers is visible, and
 * this list never invents one. Deleting is immediate and needs no additional confirmation, because
 * an allow rule only ever removes prompts, never data. A deny rule covers no command in particular,
 * so this is where it is typed; adding one can only take something away from the agent.
 */
export function PermissionRulesPanel() {
  const { t } = useTranslation('settings');
  // The sibling settings rows read the singleton too: this page must render where no provider is
  // installed. Until the bridge is connected there is nothing to list, so nothing is requested.
  const { send, isConnected } = useBridge();
  const [rules, setRules] = useState<CommandRule[]>([]);
  const [deny, setDeny] = useState<DenyRule[]>([]);
  const [denyDraft, setDenyDraft] = useState('');
  const [notice, setNotice] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const response = checked(await send<{ rules: CommandRule[]; deny?: DenyRule[]; notice?: string }>(
        MessageType.GET_NATIVE_PERMISSION_RULES, {},
      ));
      setRules(Array.isArray(response.rules) ? response.rules : []);
      setDeny(Array.isArray(response.deny) ? response.deny : []);
      setNotice(typeof response.notice === 'string' ? response.notice : '');
      setError('');
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  const remove = async (id: string) => {
    setBusy(id);
    setError('');
    try {
      checked(await send(MessageType.DELETE_NATIVE_PERMISSION_RULE, { id }));
      await load();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  };

  const addDeny = async () => {
    const prefix = denyDraft.trim();
    if (!prefix) return;
    setBusy(DENY_ADD);
    setError('');
    try {
      checked(await send(MessageType.CREATE_NATIVE_PERMISSION_DENY_RULE, { prefix }));
      setDenyDraft('');
      await load();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  };

  return (
    <SettingSection title={t('permissionRules.title')} description={t('permissionRules.description')}>
      {notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {!isConnected ? null : rules.length === 0
        ? <p className="py-2 text-sm text-text-secondary">{t('permissionRules.empty')}</p>
        : <ul className="m-0 list-none divide-y divide-border-default p-0">
          {rules.map((rule) => (
            <li key={rule.id} className="flex flex-wrap items-center justify-between gap-2 py-3">
              <div className="min-w-0 flex-1 basis-48">
                <p dir="ltr" className="m-0 break-all font-mono text-sm text-text-primary">
                  {rule.prefix}
                  {!rule.active && <span className="ms-2 rounded-full bg-state-warning-bg px-2 py-0.5 text-xs text-state-warning-fg">{t('permissionRules.inactive')}</span>}
                </p>
                {!rule.active && rule.reason && <p role="status" className="m-0 break-words text-xs text-state-warning-fg">{rule.reason}</p>}
                <p className="m-0 break-all text-xs text-text-secondary">
                  {t('permissionRules.shell')}: {folderName(rule.shell)}
                  {rule.roots.length > 0 && ` · ${t('permissionRules.project')}: ${folderName(rule.roots[0])}`}
                </p>
              </div>
              <button
                type="button"
                disabled={busy === rule.id}
                onClick={() => { void remove(rule.id); }}
                className="rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                {t('permissionRules.delete')}
              </button>
            </li>
          ))}
        </ul>}
      {isConnected && <div className="border-t border-border-default pt-3">
        <h4 className="m-0 text-sm font-medium text-text-primary">{t('permissionRules.denyTitle')}</h4>
        <p className="m-0 pb-2 text-xs text-text-secondary">{t('permissionRules.denyDescription')}</p>
        {deny.length === 0
          ? <p className="py-2 text-sm text-text-secondary">{t('permissionRules.denyEmpty')}</p>
          : <ul className="m-0 list-none divide-y divide-border-default p-0">
            {deny.map((rule) => (
              <li key={rule.id} className="flex flex-wrap items-center justify-between gap-2 py-2">
                <p dir="ltr" className="m-0 min-w-0 flex-1 basis-48 break-all font-mono text-sm text-text-primary">{rule.prefix}</p>
                <button
                  type="button"
                  disabled={busy === rule.id}
                  onClick={() => { void remove(rule.id); }}
                  className="rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
                >
                  {t('permissionRules.delete')}
                </button>
              </li>
            ))}
          </ul>}
        <form
          className="flex flex-wrap items-center gap-2 pt-2"
          onSubmit={(event) => { event.preventDefault(); void addDeny(); }}
        >
          <input
            dir="ltr"
            value={denyDraft}
            onChange={(event) => setDenyDraft(event.target.value)}
            aria-label={t('permissionRules.denyPlaceholder')}
            placeholder={t('permissionRules.denyPlaceholder')}
            className="min-w-0 flex-1 basis-48 rounded-md border border-border-default bg-transparent px-3 py-1.5 font-mono text-sm text-text-primary focus:border-border-focus focus:outline-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
          />
          <button
            type="submit"
            disabled={busy === DENY_ADD || !denyDraft.trim()}
            className="rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
          >
            {t('permissionRules.denyAdd')}
          </button>
        </form>
      </div>}
    </SettingSection>
  );
}
