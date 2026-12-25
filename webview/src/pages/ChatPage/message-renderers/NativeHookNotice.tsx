import { useState } from 'react';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { Route } from '@/router';
import type { EngineEvent } from '@/shared';
import { openSettingsAt } from '@/utils/openSettingsAt';

type HookRun = Extract<EngineEvent, { type: 'hook_run' }>;

/** What the core records for a `SessionStart` block, which this row shows translated instead. */
const IGNORED_SESSION_START = 'A SessionStart hook cannot block; its result was ignored.';

/** What the core recorded for a hook a stopped turn killed, before it had its own decision word. */
const CANCELLED_BY_STOP = 'The hook was stopped because the turn was cancelled.';

const ROW = 'my-1.5 rounded-lg border border-border-default/50 bg-surface-hover px-4 py-2 text-sm text-text-secondary';

/**
 * One of the user's own hook commands had something to say. A block, a denial, an `ask`, a
 * warning or added context is one compact row; the exact command is behind the disclosure, and a
 * successful hook that said nothing never produces a row at all.
 *
 * The wording follows the event: a `PostToolUse` block cannot stop what already ran and a `Stop`
 * block asks for one more step, so neither of them reads "blocked this".
 */
function HookRunNotice({ hook }: { hook: HookRun }) {
  const { t } = useTranslation('chat');
  const [open, setOpen] = useState(false);
  const reason = hook.reason ?? hook.stderrSummary ?? '';
  const given = reason || t('native.hook.noReason');
  // Pressing Stop is not the hook's failure, so it is not drawn as one. A row written before the
  // core had a `cancelled` decision is recognized by the text it recorded.
  const cancelled = hook.decision === 'cancelled' || hook.warning === CANCELLED_BY_STOP;
  const problem = !cancelled && (hook.decision === 'error' || Boolean(hook.timedOut));
  const blocked = hook.decision === 'deny' || hook.decision === 'block';
  const session = hook.hookEvent === 'SessionStart';
  // A SessionStart block has no effect: the recorded warning is the whole row.
  const ignored = session && (blocked || hook.decision === 'ask');
  const text = cancelled
    ? t('native.hook.cancelled')
    : problem
      // The whole recorded warning is the sentence: exit code, stderr and all.
      ? t('native.hook.warning', { event: hook.hookEvent, reason: hook.warning ?? given })
      : hook.decision === 'ask' && !session
        ? t('native.hook.asked', { event: hook.hookEvent, reason: given })
        : ignored
          ? t('native.hook.ignoredSessionStart')
          : blocked && hook.hookEvent === 'PostToolUse'
            ? t('native.hook.feedback', { reason: given })
            : blocked && (hook.hookEvent === 'Stop' || hook.hookEvent === 'SubagentStop')
              ? t('native.hook.continue', { reason: given })
              : blocked
                ? t('native.hook.blocked', { event: hook.hookEvent, reason: given })
                : hook.systemMessage ?? t('native.hook.context', { event: hook.hookEvent });
  return (
    <div role="status" className={ROW}>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(value => !value)}
        className="flex w-full items-baseline gap-2 text-start focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
      >
        <span className={problem || blocked ? 'text-state-warning-fg' : undefined}>{text}</span>
      </button>
      {/* A failure and a stop already said everything in their sentence; only the ignored-field
          notes of an otherwise ordinary row stay a paragraph of their own. */}
      {hook.warning && !cancelled && !problem && !(ignored && hook.warning === IGNORED_SESSION_START) && (
        <p className="mt-1 text-xs text-state-warning-fg">{hook.warning}</p>
      )}
      {!cancelled && hook.systemMessage && hook.systemMessage !== text && (
        <p className="mt-1 whitespace-pre-wrap break-words text-xs text-text-secondary">{hook.systemMessage}</p>
      )}
      {open && (
        <dl className="mt-2 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
          <dt className="text-text-tertiary">{t('native.hook.eventLabel')}</dt>
          <dd className="m-0">{hook.hookEvent}</dd>
          <dt className="text-text-tertiary">{t('native.hook.commandLabel')}</dt>
          <dd className="m-0 min-w-0 whitespace-pre-wrap break-all font-mono" dir="ltr">{hook.command}</dd>
          <dt className="text-text-tertiary">{t('native.hook.resultLabel')}</dt>
          <dd className="m-0">{hook.timedOut
            ? t('native.hook.timedOut', { seconds: Math.round(hook.durationMs / 1000) })
            : t('native.hook.exitCode', { code: hook.exitCode ?? '—' })}</dd>
        </dl>
      )}
    </div>
  );
}

/**
 * One of the app's own checks asked or refused: its name in the reader's language and the way to its
 * switch. The recorded reason is an English sentence for the model, and there is no command to show.
 */
function AppCheckNotice({ hook }: { hook: HookRun }) {
  const { t } = useTranslation(['chat', 'settings']);
  const title = t(`settings:hooks.app.${hook.appHook}.title`, { defaultValue: '' });
  // A check of a newer version has no name here: its recorded sentence is shown, as a hook's is.
  if (!title) return <HookRunNotice hook={hook} />;
  return (
    <div role="status" className={`${ROW} flex flex-wrap items-center justify-between gap-x-4 gap-y-1`}>
      <span className={hook.decision === 'deny' ? 'text-state-warning-fg' : undefined}>{t('native.hook.appCheck', { title })}</span>
      <Button variant="quiet" size="sm"
        onClick={() => { void openSettingsAt(Route.SETTINGS_PERMISSIONS, { settingId: 'app-checks' }); }}>
        {t('settings:search.open')}
      </Button>
    </div>
  );
}

export function NativeHookNotice({ hook }: { hook: HookRun }) {
  return hook.appHook ? <AppCheckNotice hook={hook} /> : <HookRunNotice hook={hook} />;
}
