import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import toast from 'react-hot-toast';
import {
  ArrowPathIcon,
  ArrowTopRightOnSquareIcon,
  ArrowUturnLeftIcon,
  CheckIcon,
  EnvelopeIcon,
  LockClosedIcon,
  NoSymbolIcon,
} from '@heroicons/react/24/outline';
import { PageHeader } from '@/components/AppShell/PageHeader';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { Select } from '@/components/Select';
import { isRemotePage } from '@/config/environment';
import { useStaticDocumentTitle } from '@/hooks';
import { useKeepsFocus } from '@/hooks/useKeepsFocus';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { byDay, clock, dayName, when } from './mailDays';
import { waits, type MailEntry, type MailView } from './mailTypes';
import { DraftRules } from './DraftRules';
import { ReplyDraft } from './ReplyDraft';
import { useMail, type UseMail } from './useMail';

const CARD = 'rounded-[12px] border border-border-subtle bg-surface-raised shadow-token-sm';
const ICON = 'h-3.5 w-3.5 shrink-0';
/** The choices of how often the inbox is read, in minutes. The core takes 5 to 240. */
const INTERVALS = [5, 10, 15, 30, 60, 120, 240];
/** How many summaries are drawn at first and with each "Show more": two weeks of mail can be hundreds. */
const STEP = 30;

function Notice({ tone, children }: { tone: 'error' | 'info'; children: ReactNode }) {
  return tone === 'error'
    ? <p role="alert" className="m-0 rounded-[8px] bg-state-error-bg px-3 py-2 text-sm text-state-error-fg">{children}</p>
    : <p role="status" className="m-0 rounded-[8px] bg-surface-sunken px-3 py-2 text-sm text-text-secondary">{children}</p>;
}

/** What the page is, what is read and where it goes, with the button that turns it on. */
function Intro({ view, onTurnOn }: { view: MailView; onTurnOn: () => void }) {
  const { t } = useTranslation('mail');
  const points = [
    t('intro.reads'),
    view.model
      ? t(view.model.host ? 'intro.goesTo' : 'intro.goesToModel', { model: view.model.name, host: view.model.host ?? '' })
      : t('intro.noModel'),
    t('intro.private'),
    t('intro.neverSends'),
  ];
  return (
    <section data-mail-intro className={`flex flex-col gap-4 p-5 ${CARD}`}>
      <div className="flex items-start gap-3">
        <span aria-hidden="true" className="grid h-10 w-10 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
          <EnvelopeIcon className="h-5 w-5" />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="m-0 text-body font-semibold text-text-primary">{t('intro.title')}</h2>
          <p className="m-0 mt-1 max-w-[62ch] text-sm leading-relaxed text-text-secondary">{t('intro.body')}</p>
        </div>
      </div>
      <ul className="m-0 flex max-w-[66ch] list-disc flex-col gap-1.5 ps-5 text-sm leading-relaxed text-text-secondary">
        {points.map(point => <li key={point}>{point}</li>)}
      </ul>
      <div className="flex flex-wrap gap-2">
        <Button variant="primary" size="lg" onClick={onTurnOn}>{t('intro.turnOn')}</Button>
        {!view.model && (
          <Button size="lg" onClick={() => void openSettingsAt(Route.SETTINGS_MODEL)}>{t('connectModel')}</Button>
        )}
      </div>
    </section>
  );
}

/** What the last check came to, in one line; the reasons it could not finish stand in a notice of their own. */
function statusLine(view: MailView, t: (key: string, values?: Record<string, unknown>) => string, language: string): string {
  const { phase, checkedAt } = view.status;
  if (phase === 'checking') return t('status.checking');
  if (checkedAt !== null) return t('status.checked', { when: when(checkedAt, language) });
  return phase === 'waiting' ? t('status.waiting') : t('status.never');
}

/** The row over the list: when the inbox was read last, how often it is, reading it now and turning it off. */
function Toolbar({ view, mail, onTurnOff }: { view: MailView; mail: UseMail; onTurnOff: () => void }) {
  const { t, i18n } = useTranslation('mail');
  const checking = view.status.phase === 'checking';
  const checkButton = useRef<HTMLButtonElement>(null);
  useKeepsFocus(checkButton, checking);
  // A number the user wrote into the file by hand stays a choice.
  const intervals = [...new Set([...INTERVALS, view.everyMinutes])].sort((a, b) => a - b);
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
      <p role="status" className="m-0 min-w-[180px] flex-1 text-sm text-text-secondary">{statusLine(view, t, i18n.language)}</p>
      <Select
        ariaLabel={t('every.label')}
        title={t('every.label')}
        value={String(view.everyMinutes)}
        onChange={value => void mail.update({ everyMinutes: Number(value) })}
        options={intervals.map(minutes => ({
          value: String(minutes),
          label: minutes % 60 === 0 ? t('every.hours', { count: minutes / 60 }) : t('every.minutes', { count: minutes }),
        }))}
      />
      <Button ref={checkButton} onClick={() => void mail.check()} disabled={checking}>
        <ArrowPathIcon className={`${ICON} ${checking ? 'motion-safe:animate-spin' : ''}`} aria-hidden="true" />{t('checkNow')}
      </Button>
      <Button variant="quiet" onClick={onTurnOff}>{t('turnOff')}</Button>
    </div>
  );
}

function Problem({ view }: { view: MailView }) {
  const { t } = useTranslation('mail');
  switch (view.status.phase) {
    case 'noOutlook':
      return <Notice tone="info">{t('status.noOutlook')}</Notice>;
    case 'noModel':
      return (
        <div className="flex flex-wrap items-center gap-2">
          <div className="min-w-0 flex-1"><Notice tone="error">{t('status.noModel', { reason: view.status.error ?? '' })}</Notice></div>
          <Button onClick={() => void openSettingsAt(Route.SETTINGS_MODEL)}>{t('connectModel')}</Button>
        </div>
      );
    case 'failed':
      return <Notice tone="error">{t('status.failed', { reason: view.status.error ?? '' })}</Notice>;
    default:
      return null;
  }
}

/** What stands where the summary would, or says what became of the mail. */
function markOf(mail: MailEntry): 'answered' | 'done' | 'gone' | null {
  if (!mail.needsReply) return null;
  if (mail.answered) return 'answered';
  if (mail.done) return 'done';
  return mail.gone ? 'gone' : null;
}

function MailRow({ mail, time, actions, onOpen, reply }: {
  mail: MailEntry;
  time: string;
  actions?: ReactNode;
  /** Absent on a paired device: Outlook would open on the computer, unseen. */
  onOpen?: () => void;
  /** The reply drafted for it, or that one is being written. */
  reply?: ReactNode;
}) {
  const { t } = useTranslation('mail');
  const headingId = useId();
  const mark = markOf(mail);
  const waiting = waits(mail);
  const canOpen = onOpen !== undefined && !mail.gone;
  return (
    <li data-mail={mail.id} aria-labelledby={headingId} className="flex flex-col gap-1.5 px-4 py-3">
      <div className="flex items-baseline gap-3">
        <h3 id={headingId} className="m-0 min-w-0 flex-1 text-sm leading-snug">
          <bdi className="font-semibold text-text-primary">{mail.from || t('nobody')}</bdi>
          <span className="mx-0.5 text-text-tertiary"> · </span>
          <bdi className="font-normal text-text-secondary">{mail.subject || t('noSubject')}</bdi>
        </h3>
        <span className="shrink-0 text-xs tabular-nums text-text-tertiary">{time}</span>
        {/* A mail that only informs is one glance: its action is an icon, not a line of its own. */}
        {canOpen && !waiting && (
          <button type="button" className={`${ICON_BUTTON_CLASS} -my-1.5 -me-2 shrink-0 self-center`} onClick={onOpen} aria-label={t('open')} title={t('open')}>
            <ArrowTopRightOnSquareIcon className={ICON} aria-hidden="true" />
          </button>
        )}
      </div>
      <p className="m-0 max-w-[72ch] text-sm leading-relaxed text-text-primary">
        {mail.private
          ? <span className="inline-flex items-center gap-1.5 text-text-tertiary"><LockClosedIcon className={ICON} aria-hidden="true" />{t('private')}</span>
          : mail.summary ?? <span className="text-text-tertiary">{t('noSummary')}</span>}
      </p>
      {waiting && (mail.ask || mail.due) && (
        <p className="m-0 max-w-[72ch] border-s-2 border-accent-primary ps-3 text-sm leading-relaxed text-text-primary">
          {mail.ask && <><span className="font-medium">{t('ask')}</span> {mail.ask}</>}
          {mail.ask && mail.due && <span className="mx-0.5 text-text-tertiary"> · </span>}
          {mail.due && <><span className="font-medium">{t('due')}</span> {mail.due}</>}
        </p>
      )}
      {reply}
      {((canOpen && waiting) || actions || mark) && (
        <div className="-ms-2 flex flex-wrap items-center gap-1">
          {canOpen && waiting && (
            <Button variant="quiet" size="sm" onClick={onOpen}>
              <ArrowTopRightOnSquareIcon className={ICON} aria-hidden="true" />{t('open')}
            </Button>
          )}
          {actions}
          {mark && <span className="px-2 text-xs text-text-tertiary">{t(`mark.${mark}`)}</span>}
        </div>
      )}
    </li>
  );
}

function Lists({ view, mail, onMove, confirm }: {
  view: MailView;
  mail: UseMail;
  onMove: () => void;
  confirm: ReturnType<typeof useConfirmDialog>['confirm'];
}) {
  const { t, i18n } = useTranslation('mail');
  const [shown, setShown] = useState(STEP);
  const newestFirst = [...view.mails].sort((a, b) => b.received - a.received);
  const waiting = newestFirst.filter(waits);
  const others = newestFirst.filter(each => !waits(each));
  const opener = (entry: MailEntry) => (isRemotePage() ? undefined : () => {
    void mail.open(entry.id).then(opened => { if (!opened) toast.error(t('openFailed')); });
  });
  const [sending, setSending] = useState<ReadonlySet<string>>(new Set());
  const send = async (entry: MailEntry, text: string, hasGap: boolean) => {
    const name = entry.replyTo || entry.from || t('nobody');
    const sure = await confirm({
      title: t('reply.confirm.title', { name }),
      message: `${t('reply.confirm.message')}${hasGap ? ` ${t('reply.gap')}` : ''}`,
      confirmLabel: t('reply.send'),
    });
    if (!sure) return;
    setSending(now => new Set(now).add(entry.id));
    onMove();
    const result = await mail.reply(entry.id, text);
    setSending(now => new Set([...now].filter(id => id !== entry.id)));
    if (result === 'sent') toast.success(t('reply.sent', { name }));
    if (result === 'closed') toast.error(t('openFailed'));
  };
  const replyOf = (entry: MailEntry) => {
    if (entry.draft !== undefined) {
      return (
        <ReplyDraft
          mail={{ ...entry, draft: entry.draft }}
          readOnly={isRemotePage()}
          sending={sending.has(entry.id)}
          onChange={draft => void mail.setDraft(entry.id, draft)}
          onSend={(text, hasGap) => void send(entry, text, hasGap)}
        />
      );
    }
    if (entry.noDraftRule !== undefined) {
      return <p className="m-0 text-xs text-text-tertiary">{t('rules.applied', { sender: entry.noDraftRule })}</p>;
    }
    return view.drafting === entry.id
      ? <p role="status" className="m-0 text-xs text-text-tertiary">{t('reply.writing')}</p>
      : undefined;
  };
  /** The address says who it is even when two people share a name. */
  const senderOf = (entry: MailEntry) => entry.address || entry.from;
  const noDraftFor = async (entry: MailEntry) => {
    onMove();
    if (await mail.update({ noDraftAdd: senderOf(entry) })) toast.success(t('rules.added', { sender: entry.from || senderOf(entry) }));
  };
  const setDone = (id: string, done: boolean) => {
    onMove();
    void mail.setDone(id, done);
  };
  return (
    <>
      <section aria-labelledby="mail-waiting" className="space-y-2">
        <h2 id="mail-waiting" className="m-0 text-sm font-semibold text-text-primary">
          {t('waiting.title')}{waiting.length > 0 && <span className="ms-1.5 font-normal tabular-nums text-text-tertiary">{waiting.length}</span>}
        </h2>
        {waiting.length === 0
          ? <p className="m-0 text-sm text-text-secondary">{t('waiting.none')}</p>
          : (
            <ul className={`m-0 list-none divide-y divide-border-subtle p-0 ${CARD}`}>
              {waiting.map(each => (
                <MailRow
                  key={each.id}
                  mail={each}
                  time={when(each.received, i18n.language)}
                  onOpen={opener(each)}
                  reply={replyOf(each)}
                  actions={(
                    <>
                      <Button variant="quiet" size="sm" onClick={() => setDone(each.id, true)} title={t('doneHint')}>
                        <CheckIcon className={ICON} aria-hidden="true" />{t('done')}
                      </Button>
                      {!each.private && each.noDraftRule === undefined && senderOf(each) !== '' && (
                        <Button variant="quiet" size="sm" disabled={sending.has(each.id)} onClick={() => void noDraftFor(each)} title={t('rules.fromMailHint', { sender: senderOf(each) })}>
                          <NoSymbolIcon className={ICON} aria-hidden="true" />{t('rules.fromMail')}
                        </Button>
                      )}
                    </>
                  )}
                />
              ))}
            </ul>
          )}
      </section>
      {others.length > 0 && (
        <section aria-labelledby="mail-others" className="space-y-3">
          <h2 id="mail-others" className="m-0 text-sm font-semibold text-text-primary">{t('others.title')}</h2>
          {byDay(others.slice(0, shown)).map(({ day, mails }) => (
            <div key={day} className="space-y-1.5">
              <p className="m-0 text-xs font-medium text-text-tertiary">{dayName(day, i18n.language)}</p>
              <ul className={`m-0 list-none divide-y divide-border-subtle p-0 ${CARD}`}>
                {mails.map(each => (
                  <MailRow
                    key={each.id}
                    mail={each}
                    time={clock(each.received, i18n.language)}
                    onOpen={opener(each)}
                    actions={markOf(each) === 'done' && (
                      <Button variant="quiet" size="sm" onClick={() => setDone(each.id, false)}>
                        <ArrowUturnLeftIcon className={ICON} aria-hidden="true" />{t('undone')}
                      </Button>
                    )}
                  />
                ))}
              </ul>
            </div>
          ))}
          {others.length > shown && (
            <Button onClick={() => setShown(count => count + STEP)}>{t('others.more', { count: others.length - shown })}</Button>
          )}
        </section>
      )}
    </>
  );
}

/**
 * The mail: what came into the user's Outlook inbox, summed up by the model they chose, with the ones
 * that wait for their answer first. Off until the user turns it on here, because the text of a mail
 * then goes to the model's provider. The core reads the inbox on a timer and tells of a mail that
 * waits for an answer (`handlers/mail.rs`), with a reply drafted for each; one is sent only when the
 * user presses Send and says yes. A page of the app shell that belongs to no project.
 */
export function MailPage() {
  const { t } = useTranslation('mail');
  useStaticDocumentTitle(t('title'));
  const mail = useMail();
  const { view, error } = mail;
  const { confirm, confirmDialog } = useConfirmDialog();
  // A button that turns mail on or off, or moves a mail, goes away with what it did: the keyboard
  // goes on inside the page instead of at the top of the window.
  const body = useRef<HTMLDivElement>(null);
  const acted = useRef(false);
  useEffect(() => {
    if (acted.current && document.activeElement === document.body) body.current?.focus({ preventScroll: true });
    acted.current = false;
  }, [view]);
  const on = view?.enabled ?? false;
  const turn = (enabled: boolean) => {
    acted.current = true;
    return mail.update({ enabled });
  };

  const turnOff = async () => {
    const sure = await confirm({ title: t('off.title'), message: t('off.message'), confirmLabel: t('off.confirm') });
    if (sure) await turn(false);
  };

  return (
    <div className="scene-through flex h-full flex-col bg-surface-base">
      <PageHeader back title={t('title')} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div ref={body} tabIndex={-1} className="mx-auto w-full max-w-3xl space-y-5 px-5 py-6 outline-none">
          {error && <Notice tone="error">{error}</Notice>}
          {view?.notice && <Notice tone="error">{view.notice}</Notice>}
          {view && !view.supported && <Notice tone="info">{t('unsupported')}</Notice>}
          {view?.supported && !on && <Intro view={view} onTurnOn={() => void turn(true)} />}
          {view && on && (
            <>
              <Toolbar view={view} mail={mail} onTurnOff={() => void turnOff()} />
              <DraftRules
                rules={view.noDraftFor}
                onAdd={sender => mail.update({ noDraftAdd: sender })}
                onRemove={sender => mail.update({ noDraftRemove: sender })}
              />
              <Problem view={view} />
              <Lists view={view} mail={mail} onMove={() => { acted.current = true; }} confirm={confirm} />
            </>
          )}
        </div>
      </div>
      {confirmDialog}
    </div>
  );
}
