import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeHookList, type NativeHookState } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingSection } from '../common';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:border-border-focus';
const FIELD = `w-full rounded-md border border-border-control bg-surface-base px-2 py-1.5 text-sm text-text-primary ${FOCUS}`;

const EVENTS = ['SessionStart', 'UserPromptSubmit', 'PreToolUse', 'PostToolUse', 'Stop', 'SubagentStop'] as const;

// Both default shells (PowerShell and sh) emit the quoted JSON unchanged.
const ASK_COMMAND = `echo '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask"}}'`;
const PRESETS = [
  { label: 'hooks.datePreset', event: 'SessionStart', matcher: '', command: 'date' },
  { label: 'hooks.commandPreset', event: 'PreToolUse', matcher: 'run_command', command: ASK_COMMAND },
  { label: 'hooks.editPreset', event: 'PreToolUse', matcher: 'edit_file|write_file|apply_patch', command: ASK_COMMAND },
] as const;

const STATE_KEY = {
  enabled: 'hooks.stateEnabled', changed: 'hooks.stateChanged',
  notEnabled: 'hooks.stateNotEnabled', broken: 'hooks.stateBroken',
} as const;

function emptyForm() {
  return { event: 'PreToolUse', matcher: '', command: '', timeout: '', shell: '' };
}

/**
 * The user's own command hooks. They run as the user, outside the sandbox, at moments in the
 * agent's work; they can stop or question an action and can never approve one. The file is global
 * only and runs only while the grant matches its exact bytes, so an outside edit stops every hook
 * until it is reviewed and enabled again.
 *
 * Above them, the hooks the app ships: checks built into it that start no command, each with a
 * switch and on until the user turns it off.
 */
export function HooksPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [list, setList] = useState<NativeHookList | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState(emptyForm);
  const [showTools, setShowTools] = useState(false);
  // The form is folded until asked for: most people read the list and never add a hook here.
  const [adding, setAdding] = useState(false);

  const load = useCallback(async () => {
    try {
      setList(await send<NativeHookList>(MessageType.GET_NATIVE_HOOKS, {}));
      setError('');
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  const apply = async (messageType: MessageType, payload: Record<string, unknown>) => {
    setBusy(true);
    setError('');
    try {
      setList(await send<NativeHookList>(messageType, payload));
      return true;
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      return false;
    } finally {
      setBusy(false);
    }
  };

  // Opening the folder changes nothing, so it must not replace the list with its own answer.
  const openFolder = async () => {
    setBusy(true);
    setError('');
    try {
      await send(MessageType.OPEN_NATIVE_HOOKS_FOLDER, {});
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  };

  // A refused Enable means the file is no longer what this page shows: show what is there now,
  // keeping the reason on screen.
  const enable = async () => {
    if (await apply(MessageType.ENABLE_NATIVE_HOOKS, { sha256: list?.sha256 ?? null })) return;
    try {
      setList(await send<NativeHookList>(MessageType.GET_NATIVE_HOOKS, {}));
    } catch {
      // The refusal already says why; a list that cannot be read again stays as it was.
    }
  };

  const add = async () => {
    const timeout = form.timeout.trim() === '' ? null : Number(form.timeout);
    const added = await apply(MessageType.ADD_NATIVE_HOOK, {
      event: form.event,
      matcher: form.matcher.trim() || null,
      command: form.command,
      timeout,
      shell: form.shell.trim() || null,
    });
    if (added) {
      setForm(emptyForm());
      setAdding(false);
    }
  };

  const hooks = list?.hooks ?? [];
  const appHooks = list?.appHooks ?? [];
  const unsupported = list?.unsupported ?? [];
  // A file with no hooks at all says that once, through `hooks.empty`, not twice.
  const shown: Exclude<NativeHookState, 'empty'> | undefined =
    list && list.state !== 'empty' ? list.state : undefined;
  return (
    <SettingSection
      title={t('hooks.title')}
      description={t('hooks.description')}
      titleAction={<button type="button" disabled={!isConnected || busy}
        onClick={() => { void openFolder(); }}
        className={`rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 ${FOCUS}`}>
        {t('hooks.openFolder')}
      </button>}
    >
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {appHooks.length > 0 && (<>
        <div className="mb-3 border-b border-border-default pb-1">
          <p className="m-0 text-sm font-medium text-text-primary">{t('hooks.appTitle')}</p>
          <p className="m-0 text-xs text-text-secondary">{t('hooks.appDescription')}</p>
          {list?.appHooksNotice && <p className="m-0 pt-1 text-sm text-state-warning-fg">{list.appHooksNotice}</p>}
          <ul className="m-0 list-none divide-y divide-border-default p-0">
            {appHooks.map(hook => {
              const title = t(`hooks.app.${hook.id}.title`, { defaultValue: hook.title });
              const description = t(`hooks.app.${hook.id}.description`, { defaultValue: hook.description });
              return (
                <li key={hook.id} className="flex flex-wrap items-start justify-between gap-2 py-3">
                  <div className="min-w-0 flex-1 basis-56">
                    <p className="m-0 text-sm text-text-primary">{title}</p>
                    <p className="m-0 line-clamp-2 text-xs text-text-secondary" title={description}>{description}</p>
                    <p dir="ltr" className="m-0 text-xs tracking-wide text-text-tertiary">
                      {hook.event} · {hook.tools.join('|')}
                    </p>
                  </div>
                  <ToggleSwitch checked={hook.enabled} disabled={busy} ariaLabel={title}
                    onChange={enabled => { void apply(MessageType.SET_NATIVE_APP_HOOK_ENABLED, { id: hook.id, enabled }); }} />
                </li>
              );
            })}
          </ul>
        </div>
        <p className="m-0 pb-1 text-sm font-medium text-text-primary">{t('hooks.userTitle')}</p>
      </>)}
      {shown && (
        <div className="space-y-3 pb-3">
          <p className="m-0 text-sm" role="status">
            <span className="font-medium text-text-primary">{t(STATE_KEY[shown])}</span>
          </p>
          {shown === 'broken' && list?.notice && (
            <p className="m-0 text-sm text-state-warning-fg">{t('hooks.brokenReason', { reason: list.notice })}</p>
          )}
          {(shown === 'changed' || shown === 'notEnabled') && (
            <button type="button" disabled={busy}
              onClick={() => { void enable(); }}
              className={`rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 ${FOCUS}`}>
              {t('hooks.enable')}
            </button>
          )}
        </div>
      )}
      {isConnected && hooks.length === 0 && <p className="py-2 text-sm text-text-secondary">{t('hooks.empty')}</p>}
      {hooks.length > 0 && (
        <ul className="m-0 list-none divide-y divide-border-default p-0">
          {hooks.map(hook => (
            <li key={hook.id} className="flex flex-wrap items-start justify-between gap-2 py-3">
              <div className="min-w-0 flex-1 basis-56">
                <p className="m-0 text-xs tracking-wide text-text-tertiary">
                  {hook.event}{hook.matcher ? ` · ${hook.matcher}` : ''}
                  {hook.timeout ? ` · ${hook.timeout} s` : ''}
                  {hook.shell ? ` · ${hook.shell}` : ''}
                </p>
                <p dir="ltr" className="m-0 whitespace-pre-wrap break-all font-mono text-sm text-text-primary">{hook.command}</p>
              </div>
              <button type="button" disabled={busy}
                onClick={() => { void apply(MessageType.DELETE_NATIVE_HOOK, { id: hook.id }); }}
                className={`rounded-md border border-border-default px-3 py-1 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 ${FOCUS}`}>
                {t('hooks.delete')}
              </button>
            </li>
          ))}
        </ul>
      )}
      {unsupported.length > 0 && (
        <div className="pt-3">
          <p className="m-0 pb-1 text-sm font-medium text-text-primary">{t('hooks.unsupportedTitle')}</p>
          <ul className="m-0 list-none p-0 text-xs text-text-secondary">
            {unsupported.map((entry, index) => (
              <li key={index} dir="ltr" className="font-mono">{t('hooks.unsupportedRow', { event: entry.event, type: entry.type })}</li>
            ))}
          </ul>
        </div>
      )}
      <div className="mt-4 border-t border-border-default py-4">
        <fieldset className="flex flex-wrap gap-2 pb-3">
          <legend className="mb-1 text-sm text-text-secondary">{t('hooks.presets')}</legend>
          {PRESETS.map(({ label, ...preset }) => (
            <button key={label} type="button" disabled={busy}
              className={`rounded-md border border-border-default px-2.5 py-1 text-sm text-text-primary hover:bg-surface-hover ${FOCUS}`}
              onClick={() => { setForm({ ...emptyForm(), ...preset }); setAdding(true); }}>
              {t(label)}
            </button>
          ))}
        </fieldset>
        <button type="button" aria-expanded={adding}
          onClick={() => setAdding(value => !value)}
          className={`rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay ${FOCUS}`}>
          {t('hooks.addTitle')}
        </button>
        {adding && <div className="mt-3 space-y-3">
          <div className="grid gap-3 sm:grid-cols-2">
            <label className="block text-sm text-text-secondary">
              {t('hooks.event')}
              <select className={FIELD} aria-label={t('hooks.event')} value={form.event}
                onChange={event => setForm(current => ({ ...current, event: event.target.value }))}>
                {EVENTS.map(name => <option key={name} value={name}>{name}</option>)}
              </select>
            </label>
            <label className="block text-sm text-text-secondary">
              {t('hooks.matcher')}
              <input type="text" dir="ltr" aria-label={t('hooks.matcher')} className={`${FIELD} font-mono`} value={form.matcher}
                onChange={event => setForm(current => ({ ...current, matcher: event.target.value }))} />
              <span className="mt-1 block text-xs text-text-tertiary">{t('hooks.matcherHint')}</span>
            </label>
          </div>
          <label className="block text-sm text-text-secondary">
            {t('hooks.command')}
            <textarea dir="ltr" rows={2} aria-label={t('hooks.command')} className={`${FIELD} font-mono`} value={form.command}
              onChange={event => setForm(current => ({ ...current, command: event.target.value }))} />
            <span className="mt-1 block text-xs text-text-tertiary">{t('hooks.commandHint')}</span>
          </label>
          <div className="grid gap-3 sm:grid-cols-2">
            <label className="block text-sm text-text-secondary">
              {t('hooks.timeout')}
              <input type="number" min={1} max={600} dir="ltr" aria-label={t('hooks.timeout')} className={FIELD} value={form.timeout}
                onChange={event => setForm(current => ({ ...current, timeout: event.target.value }))} />
              <span className="mt-1 block text-xs text-text-tertiary">{t('hooks.timeoutHint')}</span>
            </label>
            <label className="block text-sm text-text-secondary">
              {t('hooks.shell')}
              <input type="text" dir="ltr" aria-label={t('hooks.shell')} className={`${FIELD} font-mono`} value={form.shell}
                placeholder={t('hooks.shellDefault', { shell: list?.defaultShell ?? '' })}
                onChange={event => setForm(current => ({ ...current, shell: event.target.value }))} />
            </label>
          </div>
          <button type="button" disabled={busy || !isConnected || form.command.trim() === ''}
            onClick={() => { void add(); }}
            className={`rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-60 ${FOCUS}`}>
            {t('hooks.add')}
          </button>
          <div>
            <button type="button" aria-expanded={showTools}
              onClick={() => setShowTools(value => !value)}
              className={`rounded text-sm text-text-secondary underline ${FOCUS}`}>
              {t('hooks.toolNames')}
            </button>
            {showTools && list && (
              <div className="mt-2">
                <p dir="ltr" className="m-0 break-all font-mono text-xs text-text-primary">
                  {(list.toolNames ?? []).join(' · ')}
                </p>
                <p className="mt-1 text-xs text-text-tertiary">{t('hooks.toolNamesNote')}</p>
              </div>
            )}
          </div>
        </div>}
      </div>
    </SettingSection>
  );
}
