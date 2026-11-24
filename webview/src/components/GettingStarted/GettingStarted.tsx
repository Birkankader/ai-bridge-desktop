import { useEffect, useId, useState } from 'react';
import { CheckIcon, ChevronDownIcon, ChevronRightIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { OPEN_FOLDER_EVENT } from '@/components/AppShell/railState';
import { useTranslation } from '@/i18n';
import { insertIntoComposer } from '@/pages/ChatPage/ChatInput/composerEvents';
import { Route } from '@/router';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { openTeams } from '@/utils/openTeams';
import { hideGettingStarted, markGettingStarted, useGettingStarted, type StickyStep } from './gettingStartedStore';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus';
const ICON_BUTTON = `grid h-7 w-7 shrink-0 place-items-center rounded-[8px] text-text-tertiary transition-colors hover:bg-surface-hover hover:text-text-primary ${FOCUS}`;

export const GETTING_STARTED_STEPS = ['connect', 'folder', 'message', 'plan', 'team'] as const;
export type GettingStartedStep = (typeof GETTING_STARTED_STEPS)[number];

interface Props {
  /** The built-in agent has an endpoint, a key and a model. */
  connected: boolean;
  /** The window is in a project folder (not in the folder of the chats without a project). */
  inProject: boolean;
  /** This environment has a chat: a first message was sent at some time. */
  hasChats: boolean;
  /** The chat is in plan mode. */
  inPlanMode: boolean;
  /** Put the chat into plan mode; absent where the mode cannot be picked. */
  onPlanMode?: () => void;
  /** Open the setup wizard for the connect step; absent opens Settings › Agents & models. */
  onConnect?: () => void;
}

/**
 * The getting-started list on the welcome screen of a chat on the built-in agent: five first
 * steps, each ticked when the app sees it done. One line while closed (how far the user is and the
 * next step, which is a button that leads to it), the five steps when opened. It goes away when
 * the last one is done or the user closes it, and does not come back.
 *
 * It asks the core for nothing: what is done is read from what the welcome screen already knows,
 * and what cannot be read later (a mode once picked, a team once chosen) is remembered by
 * {@link markGettingStarted} where it happens.
 */
export function GettingStarted({ connected, inProject, hasChats, inPlanMode, onPlanMode, onConnect }: Props) {
  const { t } = useTranslation('chat');
  const { done, hidden } = useGettingStarted();
  const [open, setOpen] = useState(false);
  const listId = useId();

  // Seen done once is done: the list must not untick a step because the window moved elsewhere.
  useEffect(() => {
    const seen: Array<[StickyStep, boolean]> = [['folder', inProject], ['message', hasChats], ['plan', inPlanMode]];
    for (const [step, now] of seen) if (now) markGettingStarted(step);
  }, [inProject, hasChats, inPlanMode]);

  const isDone = (step: GettingStartedStep) => (step === 'connect' ? connected : done.includes(step));
  const count = GETTING_STARTED_STEPS.filter(isDone).length;
  const finished = count === GETTING_STARTED_STEPS.length;

  // The last step closes it for good, here and in every other window.
  useEffect(() => {
    if (finished) hideGettingStarted();
  }, [finished]);

  if (hidden || finished) return null;

  const run: Record<GettingStartedStep, () => void> = {
    connect: () => { if (onConnect) onConnect(); else void openSettingsAt(Route.SETTINGS_MODEL); },
    folder: () => { window.dispatchEvent(new CustomEvent(OPEN_FOLDER_EVENT)); },
    // Words to send, put into the box and left for the user: the list sends nothing.
    message: () => insertIntoComposer(t(inProject ? 'starters.explain.prompt' : 'gettingStarted.steps.message.draft')),
    plan: () => onPlanMode?.(),
    team: () => openTeams(),
  };
  // The plan step has nothing to press where the mode cannot be picked.
  const canRun = (step: GettingStartedStep) => !isDone(step) && (step !== 'plan' || onPlanMode !== undefined);
  const next = GETTING_STARTED_STEPS.find(canRun);

  return (
    <section aria-label={t('gettingStarted.title')} data-getting-started data-open={open}
      className="mt-5 w-full max-w-[440px] rounded-[12px] border border-border-subtle bg-surface-raised text-start shadow-token-sm">
      <div className="flex h-[40px] items-center gap-1 ps-3 pe-1.5">
        <span className="shrink-0 rounded-full bg-accent-primary-subtle px-2 py-0.5 text-caption font-semibold tabular-nums text-accent-primary-hover"
          title={t('gettingStarted.title')}>
          {t('gettingStarted.progress', { done: count, total: GETTING_STARTED_STEPS.length })}
        </span>
        {next ? (
          <button type="button" onClick={run[next]} title={t(`gettingStarted.steps.${next}.hint`)} data-next-step={next}
            className={`group flex h-[30px] min-w-0 flex-1 items-center gap-1.5 rounded-[8px] px-2 text-start text-sm text-text-primary transition-colors hover:bg-surface-hover ${FOCUS}`}>
            <span className="min-w-0 truncate">{t('gettingStarted.next', { step: t(`gettingStarted.steps.${next}.title`) })}</span>
            <ChevronRightIcon className="h-3.5 w-3.5 shrink-0 text-text-tertiary rtl:rotate-180" aria-hidden="true" />
          </button>
        ) : (
          <h2 className="min-w-0 flex-1 truncate px-2 text-sm text-text-primary">{t('gettingStarted.title')}</h2>
        )}
        <button type="button" onClick={() => setOpen(value => !value)} aria-expanded={open} aria-controls={listId}
          aria-label={t(open ? 'gettingStarted.hideAll' : 'gettingStarted.showAll')} title={t(open ? 'gettingStarted.hideAll' : 'gettingStarted.showAll')}
          className={ICON_BUTTON}>
          <ChevronDownIcon className={`h-4 w-4 transition-transform ${open ? 'rotate-180' : ''}`} aria-hidden="true" />
        </button>
        <button type="button" onClick={hideGettingStarted} aria-label={t('gettingStarted.hide')} title={t('gettingStarted.hide')} className={ICON_BUTTON}>
          <XMarkIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      </div>
      {open && (
        <ol id={listId} className="border-t border-border-subtle px-2 py-1.5">
          {GETTING_STARTED_STEPS.map(step => {
            const stepDone = isDone(step);
            const label = t(`gettingStarted.steps.${step}.title`);
            const mark = (
              <span aria-hidden="true"
                className={`grid h-[18px] w-[18px] shrink-0 place-items-center rounded-full border ${stepDone ? 'border-transparent bg-accent-primary-subtle text-accent-primary-hover' : 'border-border-default'}`}>
                {stepDone && <CheckIcon className="h-3 w-3" strokeWidth={2.5} />}
              </span>
            );
            return (
              <li key={step} data-step={step} data-done={stepDone}>
                {canRun(step) ? (
                  <button type="button" onClick={run[step]} title={t(`gettingStarted.steps.${step}.hint`)}
                    className={`flex h-[30px] w-full items-center gap-2.5 rounded-[8px] px-2 text-start text-sm text-text-primary transition-colors hover:bg-surface-hover ${FOCUS}`}>
                    {mark}
                    <span className="min-w-0 flex-1 truncate">{label}</span>
                  </button>
                ) : (
                  <p className="flex h-[30px] items-center gap-2.5 px-2 text-sm text-text-tertiary">
                    {mark}
                    <span className="min-w-0 flex-1 truncate">{label}</span>
                    {stepDone && <span className="sr-only">{t('gettingStarted.done')}</span>}
                  </p>
                )}
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}
