import { useRef, useState, type ClipboardEvent, type FormEvent } from 'react';
import { useLocation } from 'react-router-dom';
import { BugAntIcon, CheckCircleIcon, PaperClipIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Dialog } from '@/components/Dialog';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Select } from '@/components/Select';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { MessageType } from '@/shared';
import { SettingKey } from '@/types/settings';
import { openSettingsAt } from '@/utils/openSettingsAt';
import {
  MAX_FILES, MAX_FILE_BYTES, MAX_TEXT_CHARS, MAX_TITLE_CHARS,
  formatSize, isAddress, readFile, readReporter, recipientsOf, sessionIdOf, writeReporter,
  type BugReportAnswer, type BugReportFile,
} from './bugReport';

type Severity = 'low' | 'medium' | 'high';
const SEVERITIES: readonly Severity[] = ['low', 'medium', 'high'];

const FIELD = 'mt-1 w-full rounded-lg border border-border-control bg-surface-overlay px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary';
const LABEL = 'block text-xs font-medium text-text-secondary';

/** The send can take a while: a mail server scans what it takes. The core gives up first. */
const SEND_TIMEOUT_MS = 240_000;

/**
 * The bug report form: what happened, how to make it happen again, how bad it is, and who is
 * asking, with files (a screenshot can be pasted) and the ends of the app's logs. The core mails it
 * to the addresses of Settings › About & diagnostics through the company's mail server; until an
 * address is set the form says so and does not send.
 */
export function BugReportDialog({ onClose }: { onClose: () => void }) {
  const { t, i18n } = useTranslation('shell');
  const { send } = useBridge();
  const location = useLocation();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const recipients = recipientsOf(useSettingsOrNull()?.settings[SettingKey.BUG_REPORT_TO]);
  const titleRef = useRef<HTMLInputElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [steps, setSteps] = useState('');
  const [severity, setSeverity] = useState<Severity>('medium');
  const [reporter, setReporter] = useState(readReporter);
  const [includeLogs, setIncludeLogs] = useState(true);
  const [files, setFiles] = useState<BugReportFile[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [sent, setSent] = useState(false);
  const [touched, setTouched] = useState(false);

  const configured = recipients.length > 0;
  const fileBytes = files.reduce((total, file) => total + file.size, 0);
  const problems = {
    title: title.trim() === '' ? t('bugReport.required') : null,
    description: description.trim() === '' ? t('bugReport.required') : null,
    reporter: !isAddress(reporter) ? t('bugReport.badAddress') : null,
  };
  const valid = !problems.title && !problems.description && !problems.reporter;

  const addFiles = async (list: File[]) => {
    if (list.length === 0) return;
    setError('');
    if (files.length + list.length > MAX_FILES) {
      setError(t('bugReport.tooManyFiles', { count: MAX_FILES }));
      return;
    }
    const added = list.reduce((total, file) => total + file.size, 0);
    if (fileBytes + added > MAX_FILE_BYTES) {
      setError(t('bugReport.filesTooLarge', { size: formatSize(MAX_FILE_BYTES) }));
      return;
    }
    try {
      const read = await Promise.all(list.map(readFile));
      setFiles((current) => [...current, ...read]);
    } catch {
      setError(t('bugReport.fileUnreadable'));
    }
  };

  // A screenshot on the clipboard is added as a file; text pastes as text.
  const onPaste = (event: ClipboardEvent<HTMLDivElement>) => {
    const images = Array.from(event.clipboardData?.files ?? []).filter((file) => file.type.startsWith('image/'));
    if (images.length === 0) return;
    event.preventDefault();
    const stamp = new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-');
    void addFiles(images.map((image, index) => new File(
      [image],
      `${t('bugReport.screenshotName')}-${stamp}${images.length > 1 ? `-${index + 1}` : ''}.${image.type.split('/')[1] || 'png'}`,
      { type: image.type },
    )));
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setTouched(true);
    if (!valid || !configured || busy) return;
    setBusy(true);
    setError('');
    try {
      const answer = await send<BugReportAnswer>(MessageType.SEND_BUG_REPORT, {
        title: title.trim(),
        description: description.trim(),
        steps: steps.trim(),
        severity,
        reporter: reporter.trim(),
        includeLogs,
        language: i18n.language?.startsWith('en') ? 'en' : 'tr',
        context: {
          route: location.pathname,
          sessionId: sessionIdOf(location.pathname),
          workingDir: workingDir ?? undefined,
        },
        attachments: files.map(({ name, type, data }) => ({ name, type, data })),
      }, { timeout: SEND_TIMEOUT_MS });
      writeReporter(reporter.trim());
      if (answer.status === 'ok') {
        setSent(true);
      } else {
        const reason = t(`bugReport.failure.${answer.reason}`, { defaultValue: t('bugReport.failure.unknown') });
        setError(answer.detail ? `${reason} (${answer.detail})` : reason);
      }
    } catch (caught) {
      setError(`${t('bugReport.failure.unknown')} (${caught instanceof Error ? caught.message : String(caught)})`);
    } finally {
      setBusy(false);
    }
  };

  const heading = t('bugReport.title');
  // A closed form keeps nothing; while a send runs it stays, so its answer has somewhere to go.
  const close = () => { if (!busy) onClose(); };

  if (sent) {
    return (
      <Dialog label={heading} onClose={onClose}
        className="flex w-full max-w-md flex-col overflow-hidden rounded-[14px] border border-border-default bg-surface-raised shadow-lg">
        <div className="flex flex-col items-center gap-3 px-6 pb-5 pt-7 text-center" role="status">
          <CheckCircleIcon aria-hidden="true" className="h-10 w-10 text-state-success-fg" />
          <h2 className="text-base font-semibold text-text-primary">{t('bugReport.sentTitle')}</h2>
          <p className="text-sm text-text-secondary">{t('bugReport.sentBody', { to: recipients.join(', ') })}</p>
        </div>
        <footer className="flex justify-end border-t border-border-subtle px-5 py-3">
          <Button variant="primary" size="lg" autoFocus onClick={onClose}>{t('bugReport.close')}</Button>
        </footer>
      </Dialog>
    );
  }

  return (
    <Dialog label={heading} onClose={close} initialFocus={titleRef}
      className="flex w-full max-w-xl flex-col overflow-hidden rounded-[14px] border border-border-default bg-surface-raised shadow-lg">
      <form onSubmit={(event) => void submit(event)} noValidate className="flex min-h-0 flex-1 flex-col">
        <header className="flex shrink-0 items-start gap-3 px-5 pb-3 pt-5">
          <span aria-hidden="true" className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
            <BugAntIcon className="h-5 w-5" />
          </span>
          <div className="min-w-0 flex-1">
            <h2 className="text-base font-semibold leading-snug text-text-primary">{heading}</h2>
            <p className="mt-0.5 text-xs text-text-tertiary">{t('bugReport.subtitle')}</p>
          </div>
          <button type="button" className={ICON_BUTTON_CLASS} onClick={close} aria-label={t('bugReport.close')} title={t('bugReport.close')}>
            <XMarkIcon className="h-4 w-4" aria-hidden="true" />
          </button>
        </header>

        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-5 pb-4" onPaste={onPaste}>
          {!configured && (
            <div role="note" data-testid="bug-report-not-configured"
              className="flex flex-wrap items-center gap-2 rounded-lg border border-state-warning-border bg-state-warning-bg px-3 py-2 text-xs text-text-primary">
              <span className="min-w-0 flex-1">{t('bugReport.notConfigured')}</span>
              <Button variant="line" size="sm" onClick={() => { onClose(); void openSettingsAt(Route.SETTINGS_ABOUT); }}>
                {t('bugReport.openSettings')}
              </Button>
            </div>
          )}

          <label className={LABEL}>
            {t('bugReport.fields.title')}
            <input ref={titleRef} type="text" value={title} maxLength={MAX_TITLE_CHARS}
              onChange={(event) => setTitle(event.target.value)}
              placeholder={t('bugReport.fields.titlePlaceholder')}
              aria-invalid={(touched && !!problems.title) || undefined}
              className={FIELD} />
            {touched && problems.title && <span className="mt-1 block text-state-error-fg">{problems.title}</span>}
          </label>

          <label className={LABEL}>
            {t('bugReport.fields.description')}
            <textarea value={description} maxLength={MAX_TEXT_CHARS} rows={4}
              onChange={(event) => setDescription(event.target.value)}
              placeholder={t('bugReport.fields.descriptionPlaceholder')}
              aria-invalid={(touched && !!problems.description) || undefined}
              className={`${FIELD} resize-y`} />
            {touched && problems.description && <span className="mt-1 block text-state-error-fg">{problems.description}</span>}
          </label>

          <label className={LABEL}>
            {t('bugReport.fields.steps')}
            <textarea value={steps} maxLength={MAX_TEXT_CHARS} rows={3}
              onChange={(event) => setSteps(event.target.value)}
              placeholder={t('bugReport.fields.stepsPlaceholder')}
              className={`${FIELD} resize-y`} />
          </label>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-[10rem_1fr]">
            <div className={LABEL}>
              <span id="bug-report-severity">{t('bugReport.fields.severity')}</span>
              <Select
                ariaLabel={t('bugReport.fields.severity')}
                value={severity}
                onChange={(next) => setSeverity(next as Severity)}
                options={SEVERITIES.map((value) => ({ value, label: t(`bugReport.severity.${value}`) }))}
                className="mt-1 w-full"
              />
            </div>
            <label className={LABEL}>
              {t('bugReport.fields.reporter')}
              <input type="email" value={reporter} autoComplete="email" spellCheck={false}
                onChange={(event) => setReporter(event.target.value)}
                placeholder={t('bugReport.fields.reporterPlaceholder')}
                aria-invalid={(touched && !!problems.reporter) || undefined}
                className={FIELD} />
              {touched && problems.reporter && <span className="mt-1 block text-state-error-fg">{problems.reporter}</span>}
            </label>
          </div>

          <div>
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="line" size="sm" onClick={() => fileInput.current?.click()} disabled={files.length >= MAX_FILES}>
                <PaperClipIcon className="h-3.5 w-3.5" aria-hidden="true" />
                {t('bugReport.addFiles')}
              </Button>
              <span className="text-xs text-text-tertiary">{t('bugReport.pasteHint')}</span>
              <input ref={fileInput} type="file" multiple hidden data-testid="bug-report-file-input"
                onChange={(event) => {
                  const picked = Array.from(event.target.files ?? []);
                  event.target.value = '';
                  void addFiles(picked);
                }} />
            </div>
            {files.length > 0 && (
              <ul className="mt-2 flex flex-wrap gap-1.5" aria-label={t('bugReport.files')}>
                {files.map((file) => (
                  <li key={file.id} className="flex max-w-full items-center gap-1 rounded-md border border-border-subtle bg-surface-overlay py-0.5 pe-0.5 ps-2 text-xs text-text-secondary">
                    <span className="min-w-0 truncate" title={file.name}>{file.name}</span>
                    <span className="shrink-0 text-text-tertiary">{formatSize(file.size)}</span>
                    <button type="button" className={ICON_BUTTON_CLASS}
                      aria-label={t('bugReport.removeFile', { name: file.name })} title={t('bugReport.removeFile', { name: file.name })}
                      onClick={() => setFiles((current) => current.filter((each) => each.id !== file.id))}>
                      <XMarkIcon className="h-3.5 w-3.5" aria-hidden="true" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>

          <label className="flex items-start gap-2 text-sm text-text-primary">
            <input type="checkbox" className="mt-0.5" checked={includeLogs} onChange={(event) => setIncludeLogs(event.target.checked)} />
            <span>
              {t('bugReport.includeLogs')}
              <span className="block text-xs text-text-tertiary">{t('bugReport.includeLogsHint')}</span>
            </span>
          </label>

          {error && <p role="alert" className="rounded-lg bg-state-error-bg px-3 py-2 text-xs text-state-error-fg">{error}</p>}
        </div>

        <footer className="flex shrink-0 flex-wrap items-center gap-2 border-t border-border-subtle px-5 py-3">
          <span className="min-w-0 flex-1 truncate text-xs text-text-tertiary" title={recipients.join(', ')}>
            {configured ? t('bugReport.goesTo', { to: recipients.join(', ') }) : ''}
          </span>
          <Button variant="quiet" size="lg" onClick={close} disabled={busy}>{t('bugReport.cancel')}</Button>
          <Button variant="primary" size="lg" type="submit" disabled={!configured || busy}>
            {busy ? t('bugReport.sending') : t('bugReport.send')}
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}
