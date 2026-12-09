import { useLayoutEffect, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import { openGuide } from '@/utils/openGuide';
import { insertIntoComposer } from './ChatInput/composerEvents';

/** Where the starters of the Ledger view's welcome go: the chat page's footer, under the composer. */
export const LEDGER_WELCOME_SLOT_ID = 'ledger-welcome-slot';

/** The starter rows, in the mockup's order: each fills the composer and sends nothing. */
const STARTERS = [
  { id: 'review', prompt: 'starters.review.prompt', edits: false },
  { id: 'fix', prompt: 'ledger.starters.fix.prompt', edits: true },
  { id: 'explain', prompt: 'starters.explain.prompt', edits: false },
  { id: 'plan', prompt: 'starters.plan.prompt', edits: false },
] as const;

interface LedgerWelcomeProps {
  /** The project folder's name, or none in the folder of the chats without a project. */
  folder?: string;
  path?: string | null;
  /** The chat's model, where the agent has one to name. */
  model?: string | null;
  modeLabel: string;
  needsSetup: boolean;
  onSetUp: () => void;
  /** The getting-started line, when it is offered. */
  gettingStarted?: ReactNode;
}

/**
 * The welcome of the Ledger view: an empty record. The headline and the chat's coordinates stand
 * in the transcript; the composer below them is the record's first line, and the starters follow
 * it in the footer (a portal into the chat page's slot), so the order is the mockup's: headline,
 * composer, starters. The chat page lets the transcript take only its height meanwhile.
 */
export function LedgerWelcome({ folder, path, model, modeLabel, needsSetup, onSetUp, gettingStarted }: LedgerWelcomeProps) {
  const { t } = useTranslation('chat');
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => { setSlot(document.getElementById(LEDGER_WELCOME_SLOT_ID)); }, []);
  return (
    <div data-ledger-welcome-sheet>
      <div data-ledger-welcome-head>
        <span data-ledger-mg aria-hidden="true"><span data-live>#0000</span><span>{t('ledger.empty')}</span></span>
        <h2 data-ledger-display><span>{t('ledger.welcome.first')}</span> <span>{t('ledger.welcome.second')}</span></h2>
        <p data-ledger-welcome-meta>
          {folder && <b title={path ?? undefined}>{folder}</b>}
          {model && <span data-mono>{model}</span>}
          <span>{modeLabel}</span>
        </p>
        {/* Nothing works before the agent has a connection, so that is the one action asked for. */}
        {needsSetup && (
          <Button variant="primary" size="lg" className="mt-6" onClick={onSetUp}>
            {t('emptyState.setupAgent')}
          </Button>
        )}
      </div>
      {slot && createPortal(
        <div data-ledger-starters>
          <span data-ledger-mg aria-hidden="true"><span>{t('ledger.start')}</span></span>
          <ul aria-label={t('starters.label')}>
            {STARTERS.map(starter => (
              <li key={starter.id}>
                <button type="button" data-ledger-starter title={t('starters.editFirst')}
                  onClick={() => insertIntoComposer(t(starter.prompt))}>
                  <span data-starter-verb>{t(`ledger.starters.${starter.id}.verb`)}</span>
                  <span data-starter-line>{t(`ledger.starters.${starter.id}.line`)}</span>
                  <span data-starter-hint>{starter.edits ? t('ledger.starters.edits') : t('ledger.starters.readOnly')}</span>
                </button>
              </li>
            ))}
          </ul>
          {gettingStarted}
          {/* The way to everything this screen does not name: the guide, by the job to be done. */}
          <button type="button" data-ledger-guide onClick={openGuide}>{t('emptyState.guide')}</button>
        </div>,
        slot,
      )}
    </div>
  );
}
