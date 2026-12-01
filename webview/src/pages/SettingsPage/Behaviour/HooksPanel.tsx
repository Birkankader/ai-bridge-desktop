import { useCallback, useEffect, useState, type ReactNode } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeHookList, type NativeHookState } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { AppliesTo, ItemNotice, SettingListGroup, SettingSection, StatusChip } from '../common';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { HOOK_EVENTS, HookEvent, HookTools, useHookEventName } from './hookText';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:border-border-focus';
const FIELD = `mt-1 w-full rounded-md border border-border-control bg-surface-base px-2.5 py-1.5 text-body text-text-primary ${FOCUS}`;
const LABEL = 'block text-label font-medium text-text-secondary';
const HINT = 'mt-1 block text-caption font-normal text-text-tertiary';

// Both default shells (PowerShell and sh) emit the quoted JSON unchanged.
const ASK_COMMAND = `echo '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask"}}'`;
const PRESETS = [
  { label: 'hooks.datePreset', event: 'SessionStart', matcher: '', command: 'date' },
  { label: 'hooks.commandPreset', event: 'PreToolUse', matcher: 'run_command', command: ASK_COMMAND },
  { label: 'hooks.editPreset', event: 'PreToolUse', matcher: 'edit_file|write_file|apply_patch', command: ASK_COMMAND },
] as const;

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
  const eventName = useHookEventName();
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

  // Where the file stands: a word when it runs, a sentence (and the way out) when it does not.
  const enabledChip = shown === 'enabled'
    ? <StatusChip tone="success" role="status">{t('hooks.stateEnabled')}</StatusChip>
    : null;
  const fileState = shown && shown !== 'enabled' && (
    <div role="status">
      {shown === 'broken'
        ? <ItemNotice tone="error">{list?.notice ? t('hooks.brokenReason', { reason: list.notice }) : t('hooks.stateBroken')}</ItemNotice>
        : <ItemNotice tone="warning">{t(shown === 'changed' ? 'hooks.stateChanged' : 'hooks.stateNotEnabled')}</ItemNotice>}
      {(shown === 'changed' || shown === 'notEnabled') && (
        <Button variant="line" size="sm" className="mt-2" disabled={busy} onClick={() => { void enable(); }}>
          {t('hooks.enable')}
        </Button>
      )}
    </div>
  );
  const userHooks: ReactNode = <>
    {fileState}
    {isConnected && hooks.length === 0 && <p className="m-0 py-3 text-body text-text-secondary">{t('hooks.empty')}</p>}
    {hooks.length > 0 && (
      <ul className="m-0 mt-1 list-none divide-y divide-border-subtle p-0">
        {hooks.map(hook => (
          <li key={hook.id} className="flex items-start gap-4 py-3">
            <div className="min-w-0 flex-1">
              <p className="m-0 text-body text-text-primary"><HookEvent event={hook.event} /></p>
              <HookTools matcher={hook.matcher} />
              {(hook.timeout || hook.shell) && <p className="m-0 text-caption text-text-tertiary">
                {[hook.timeout ? `${hook.timeout} s` : null, hook.shell].filter(Boolean).join(' · ')}</p>}
              <pre dir="ltr" className="m-0 mt-2 whitespace-pre-wrap break-all rounded-md bg-surface-sunken px-2.5 py-1.5 font-mono text-label text-text-primary">{hook.command}</pre>
            </div>
            <Button variant="line" size="sm" disabled={busy}
              onClick={() => { void apply(MessageType.DELETE_NATIVE_HOOK, { id: hook.id }); }}>
              {t('hooks.delete')}
            </Button>
          </li>
        ))}
      </ul>
    )}
  </>;

  return (
    <SettingSection
      title={t('hooks.title')}
      titleBadge={<AppliesTo agents="builtIn" />}
      description={t('hooks.description')}
      titleAction={<Button variant="line" disabled={!isConnected || busy}
        onClick={() => { void openFolder(); }}>
        {t('hooks.openFolder')}
      </Button>}
    >
      {error && <p role="alert" className="m-0 pb-3 text-body text-state-error-fg">{error}</p>}
      {appHooks.length > 0 ? (<>
        <SettingListGroup title={t('hooks.appTitle')} description={t('hooks.appDescription')}>
          {list?.appHooksNotice && <ItemNotice tone="warning">{list.appHooksNotice}</ItemNotice>}
          <ul className="m-0 mt-1 list-none divide-y divide-border-subtle p-0">
            {appHooks.map(hook => {
              const title = t(`hooks.app.${hook.id}.title`, { defaultValue: hook.title });
              const description = t(`hooks.app.${hook.id}.description`, { defaultValue: hook.description });
              return (
                <li key={hook.id} className="flex items-start gap-4 py-3">
                  <div className="min-w-0 flex-1">
                    <p className="m-0 text-body font-medium text-text-primary">{title}</p>
                    <p className="m-0 mt-0.5 line-clamp-2 text-label leading-relaxed text-text-secondary" title={description}>{description}</p>
                    <p className="m-0 mt-1 text-caption text-text-tertiary">
                      <HookEvent event={hook.event} /><HookTools tools={hook.tools} inline />
                    </p>
                  </div>
                  <ToggleSwitch checked={hook.enabled} disabled={busy} ariaLabel={title}
                    onChange={enabled => { void apply(MessageType.SET_NATIVE_APP_HOOK_ENABLED, { id: hook.id, enabled }); }} />
                </li>
              );
            })}
          </ul>
        </SettingListGroup>
        <SettingListGroup title={t('hooks.userTitle')} badge={enabledChip}>{userHooks}</SettingListGroup>
      </>) : (<>
        {enabledChip && <div className="pb-1">{enabledChip}</div>}
        {userHooks}
      </>)}
      {unsupported.length > 0 && (
        <SettingListGroup title={t('hooks.unsupportedTitle')}>
          <ul className="m-0 mt-1 list-none space-y-0.5 p-0 text-label text-text-secondary">
            {unsupported.map((entry, index) => (
              <li key={index} dir="ltr" className="font-mono">{t('hooks.unsupportedRow', { event: entry.event, type: entry.type })}</li>
            ))}
          </ul>
        </SettingListGroup>
      )}
      <div className="mt-4 space-y-4 border-t border-border-subtle py-4">
        <fieldset className="m-0 min-w-0 border-0 p-0">
          <legend className="mb-2 p-0 text-label text-text-tertiary">{t('hooks.presets')}</legend>
          <div className="flex flex-wrap gap-2">
            {PRESETS.map(({ label, ...preset }) => (
              <Button variant="line" size="sm" key={label} disabled={busy}
                onClick={() => { setForm({ ...emptyForm(), ...preset }); setAdding(true); }}>
                {t(label)}
              </Button>
            ))}
          </div>
        </fieldset>
        <Button variant="line" aria-expanded={adding}
          onClick={() => setAdding(value => !value)}>
          {t('hooks.addTitle')}
        </Button>
        {adding && <div className="space-y-4 rounded-lg border border-border-subtle bg-surface-base p-4">
          <div className="grid gap-4 sm:grid-cols-2">
            <label className={LABEL}>
              {t('hooks.event')}
              <Select className="mt-1 w-full" ariaLabel={t('hooks.event')} value={form.event}
                onChange={value => setForm(current => ({ ...current, event: value }))}
                options={HOOK_EVENTS.map(name => ({ value: name, label: `${eventName(name)} · ${name}` }))} />
            </label>
            <label className={LABEL}>
              {t('hooks.matcher')}
              <input type="text" dir="ltr" aria-label={t('hooks.matcher')} className={`${FIELD} font-mono`} value={form.matcher}
                onChange={event => setForm(current => ({ ...current, matcher: event.target.value }))} />
              <span className={HINT}>{t('hooks.matcherHint')}</span>
            </label>
          </div>
          <label className={LABEL}>
            {t('hooks.command')}
            <textarea dir="ltr" rows={2} aria-label={t('hooks.command')} className={`${FIELD} font-mono`} value={form.command}
              onChange={event => setForm(current => ({ ...current, command: event.target.value }))} />
            <span className={HINT}>{t('hooks.commandHint')}</span>
          </label>
          <div className="grid gap-4 sm:grid-cols-2">
            <label className={LABEL}>
              {t('hooks.timeout')}
              <input type="number" min={1} max={600} dir="ltr" aria-label={t('hooks.timeout')} className={FIELD} value={form.timeout}
                onChange={event => setForm(current => ({ ...current, timeout: event.target.value }))} />
              <span className={HINT}>{t('hooks.timeoutHint')}</span>
            </label>
            <label className={LABEL}>
              {t('hooks.shell')}
              <input type="text" dir="ltr" aria-label={t('hooks.shell')} className={`${FIELD} font-mono`} value={form.shell}
                placeholder={t('hooks.shellDefault', { shell: list?.defaultShell ?? '' })}
                onChange={event => setForm(current => ({ ...current, shell: event.target.value }))} />
            </label>
          </div>
          <div className="flex flex-wrap items-center gap-4">
            <Button variant="primary" disabled={busy || !isConnected || form.command.trim() === ''}
              onClick={() => { void add(); }}>
              {t('hooks.add')}
            </Button>
            <button type="button" aria-expanded={showTools}
              onClick={() => setShowTools(value => !value)}
              className={`rounded text-label text-text-secondary underline underline-offset-2 ${FOCUS}`}>
              {t('hooks.toolNames')}
            </button>
          </div>
          {showTools && list && (
            <div>
              <p dir="ltr" className="m-0 break-all font-mono text-label text-text-primary">
                {(list.toolNames ?? []).join(' · ')}
              </p>
              <p className="m-0 mt-1 text-caption text-text-tertiary">{t('hooks.toolNamesNote')}</p>
            </div>
          )}
        </div>}
      </div>
    </SettingSection>
  );
}
