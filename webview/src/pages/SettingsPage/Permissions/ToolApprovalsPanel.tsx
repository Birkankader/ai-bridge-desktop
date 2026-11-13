import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';

/** The kinds of tool the built-in agent can be told to ask about differently, in the order shown. */
const GROUPS = ['edits', 'commands', 'git', 'webFetch', 'webSearch', 'mcp'] as const;
type Group = (typeof GROUPS)[number];
type Mode = 'default' | 'ask' | 'chat' | 'always';

/**
 * "Ask once, then always" keeps one exact identity for every chat, which only the groups whose reach
 * is bounded offer. An edit, a command or a Git change is never kept beyond its chat: that is what
 * accept-edits mode and command rules are for.
 */
const CAN_KEEP: readonly Group[] = ['webFetch', 'webSearch', 'mcp'];

/** A grant saved for every chat, as the core lists it. */
interface SavedGrant {
  id: string;
  group: Group;
  key: string;
  label: string;
  createdAt: string;
}

/** Some handlers report refusal in an ACK; keep that distinct from a list. */
function checked<T>(response: T): T {
  const value = response as T & { status?: string; error?: string };
  if (value?.status === 'error') throw new Error(value.error || 'Tool approvals request failed');
  return response;
}

const isGroup = (value: string): value is Group => (GROUPS as readonly string[]).includes(value);
const isMode = (value: unknown): value is Exclude<Mode, 'default'> => value === 'ask' || value === 'chat' || value === 'always';

function dateOf(value: string, language: string): string {
  const time = Date.parse(value);
  if (Number.isNaN(time)) return '';
  try {
    return new Date(time).toLocaleDateString(language);
  } catch {
    return new Date(time).toLocaleDateString();
  }
}

/**
 * How often the built-in agent asks before a tool runs, for each kind of tool, and the approvals a
 * card kept "in every chat". A group left at the default behaves exactly as before. Command rules,
 * a console run's allowed tools and full-access mode are separate choices and still apply, and a
 * delegated child never uses a saved approval.
 *
 * Deleting a saved approval is immediate: it only brings the card back.
 */
export function ToolApprovalsPanel() {
  const { t, i18n } = useTranslation('settings');
  // The sibling settings rows read the singleton too: this page must render where no provider is
  // installed. Until the bridge is connected there is nothing to list, so nothing is requested.
  const { send, isConnected } = useBridge();
  const [modes, setModes] = useState<Partial<Record<Group, Exclude<Mode, 'default'>>>>({});
  const [grants, setGrants] = useState<SavedGrant[]>([]);
  const [notice, setNotice] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const response = checked(await send<{ modes?: Record<string, unknown>; grants?: SavedGrant[]; notice?: string }>(
        MessageType.GET_NATIVE_TOOL_APPROVALS, {},
      ));
      const next: Partial<Record<Group, Exclude<Mode, 'default'>>> = {};
      for (const [group, mode] of Object.entries(response.modes ?? {})) {
        if (isGroup(group) && isMode(mode)) next[group] = mode;
      }
      setModes(next);
      setGrants(Array.isArray(response.grants) ? response.grants : []);
      setNotice(typeof response.notice === 'string' ? response.notice : '');
      setError('');
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  const setMode = async (group: Group, mode: Mode) => {
    setBusy(group);
    setError('');
    try {
      checked(await send(MessageType.UPDATE_NATIVE_TOOL_APPROVAL_MODE, { group, mode }));
      await load();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  };

  const remove = async (id: string) => {
    setBusy(id);
    setError('');
    try {
      checked(await send(MessageType.DELETE_NATIVE_TOOL_GRANT, { id }));
      await load();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  };

  const optionsFor = (group: Group): Mode[] => (CAN_KEEP.includes(group)
    ? ['ask', 'default', 'chat', 'always']
    : ['ask', 'default', 'chat']);

  return (
    <SettingSection title={t('toolApprovals.title')} description={t('toolApprovals.description')}>
      {notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {isConnected && <ul className="m-0 list-none divide-y divide-border-default p-0">
        {GROUPS.map((group) => {
          const label = t(`toolApprovals.groups.${group}`);
          return (
            <li key={group} className="flex flex-wrap items-center justify-between gap-2 py-3">
              <span className="min-w-0 flex-1 basis-48 text-sm text-text-primary">{label}</span>
              <select
                aria-label={label}
                value={modes[group] ?? 'default'}
                disabled={busy === group || !!notice}
                onChange={(event) => { void setMode(group, event.target.value as Mode); }}
                className="rounded border border-border-control bg-surface-raised px-2 py-1 text-sm text-text-primary disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
              >
                {optionsFor(group).map((mode) => (
                  <option key={mode} value={mode}>{t(`toolApprovals.modes.${mode}`)}</option>
                ))}
              </select>
            </li>
          );
        })}
      </ul>}
      {isConnected && <div className="border-t border-border-default pt-3">
        <h4 className="m-0 pb-1 text-sm font-medium text-text-primary">{t('toolApprovals.saved.title')}</h4>
        {grants.length === 0
          ? <p className="py-2 text-sm text-text-secondary">{t('toolApprovals.saved.empty')}</p>
          : <ul className="m-0 list-none divide-y divide-border-default p-0">
            {grants.map((grant) => (
              <li key={grant.id} className="flex flex-wrap items-center justify-between gap-2 py-3">
                <div className="min-w-0 flex-1 basis-48">
                  <p dir="auto" className="m-0 break-all text-sm text-text-primary">{grant.label}</p>
                  <p className="m-0 break-words text-xs text-text-secondary">
                    {t('toolApprovals.saved.group')}: {isGroup(grant.group) ? t(`toolApprovals.groups.${grant.group}`) : grant.group}
                    {dateOf(grant.createdAt, i18n.language) && ` · ${t('toolApprovals.saved.created')}: ${dateOf(grant.createdAt, i18n.language)}`}
                  </p>
                </div>
                <button
                  type="button"
                  disabled={busy === grant.id}
                  aria-label={`${t('toolApprovals.saved.delete')}: ${grant.label}`}
                  onClick={() => { void remove(grant.id); }}
                  className="rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
                >
                  {t('toolApprovals.saved.delete')}
                </button>
              </li>
            ))}
          </ul>}
      </div>}
    </SettingSection>
  );
}
