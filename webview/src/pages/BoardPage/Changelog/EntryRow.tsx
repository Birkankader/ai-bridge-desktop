import { useEffect, useId, useRef, useState } from 'react';
import { CheckIcon, PencilSquareIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { useTranslation } from '@/i18n';
import {
  CHANGELOG_KINDS,
  CHANGELOG_MAX_TEXT,
  type ChangelogEntry,
  type ChangelogEntryChange,
  type ChangelogKind,
  type ChangelogMark,
} from '@/shared';
import { GrowingTextarea } from '@/components/GrowingTextarea';
import { FIELD } from '../boardLook';
import { messageOf } from '../useWork';
import { isWritten } from './entries';

/**
 * One development and the entry written about it. The words can be typed over where they stand
 * (saved when the field is left), and three buttons say what becomes of it: **Send**, **Don't
 * send**, and **Fix**, which tells the model in the user's words how it should read instead. A mark
 * clicked again is taken back.
 */
export function EntryRow({ entry, onChange, onWrite, onRevise }: {
  entry: ChangelogEntry;
  onChange: (change: ChangelogEntryChange) => void;
  onWrite: () => void;
  onRevise: (instruction: string) => Promise<unknown>;
}) {
  const { t, i18n } = useTranslation('changelog');
  const [fixing, setFixing] = useState(false);
  const [rewriting, setRewriting] = useState(false);
  const fixButton = useRef<HTMLButtonElement>(null);
  const written = isWritten(entry);
  const onItsWay = entry.state === 'waiting' || entry.state === 'writing';
  const mark = (next: ChangelogMark) => onChange({ commit: entry.commit, mark: entry.mark === next ? null : next });
  const closeFix = () => { setFixing(false); fixButton.current?.focus(); };

  const rewrite = async (instruction: string) => {
    setRewriting(true);
    try {
      await onRevise(instruction);
      closeFix();
    } finally {
      setRewriting(false);
    }
  };

  const date = new Date(entry.date);
  const facts = [
    entry.author,
    Number.isNaN(date.getTime()) ? null : date.toLocaleDateString(i18n.language),
    entry.merged > 0 ? t('entry.merged', { count: entry.merged }) : null,
  ].filter(Boolean).join(' · ');

  return (
    <li className="changelog-entry" data-changelog-entry={entry.commit} data-mark={entry.mark ?? undefined} aria-busy={rewriting || onItsWay || undefined}>
      <div className="changelog-entry__body space-y-1.5">
        <p className="flex min-w-0 items-baseline gap-2 text-caption text-text-tertiary">
          <span className="min-w-0 truncate font-mono" title={entry.subject} dir="auto">{entry.subject}</span>
          <span className="shrink-0">{facts}</span>
        </p>
        {onItsWay
          ? <p className="changelog-entry__working">{t(`entry.${entry.state as 'waiting' | 'writing'}`)}</p>
          : entry.state === 'cancelled'
            ? <p className="text-body text-text-secondary">{t('entry.cancelled')}</p>
            : <EntryText entry={entry} disabled={rewriting} onChange={onChange} />}
        {entry.error && entry.state === 'failed' && (
          <p role="alert" className="text-label text-state-error-fg">{entry.error}</p>
        )}
        <div className="flex flex-wrap items-center gap-1.5">
          {written && (
            <Select
              value={entry.kind ?? 'other'}
              options={CHANGELOG_KINDS.map(kind => ({ value: kind, label: t(`kinds.${kind}`) }))}
              onChange={kind => onChange({ commit: entry.commit, kind: kind as ChangelogKind })}
              ariaLabel={t('entry.kind')}
              className="changelog-kind"
            />
          )}
          {entry.issues.map(issue => (
            <button
              key={issue}
              type="button"
              className="changelog-issue"
              title={t('entry.removeIssue', { issue })}
              aria-label={t('entry.removeIssue', { issue })}
              onClick={() => onChange({ commit: entry.commit, issues: entry.issues.filter(each => each !== issue) })}
            >
              {issue}
              <XMarkIcon width={11} height={11} aria-hidden="true" />
            </button>
          ))}
          {(entry.state === 'missing' || entry.state === 'failed') && (
            <Button variant="quiet" size="sm" onClick={onWrite}>{t(entry.state === 'failed' ? 'entry.tryAgain' : 'entry.write')}</Button>
          )}
          {entry.mark === null && entry.suggest === 'skip' && !entry.cancelled && (
            <span className="text-label text-text-secondary">
              {entry.reason ? t('entry.suggestSkipWhy', { reason: entry.reason }) : t('entry.suggestSkip')}
            </span>
          )}
        </div>
        {fixing && <FixForm busy={rewriting} onRewrite={rewrite} onCancel={closeFix} />}
      </div>
      <div role="group" aria-label={t('entry.decision')} className="changelog-marks">
        <button
          type="button"
          className="changelog-mark"
          data-mark="send"
          aria-pressed={entry.mark === 'send'}
          disabled={!written || rewriting}
          title={written ? undefined : t('entry.noText')}
          onClick={() => mark('send')}
        >
          <CheckIcon width={14} height={14} aria-hidden="true" />
          {t('entry.send')}
        </button>
        <button type="button" className="changelog-mark" data-mark="skip" aria-pressed={entry.mark === 'skip'} disabled={rewriting} onClick={() => mark('skip')}>
          <XMarkIcon width={14} height={14} aria-hidden="true" />
          {t('entry.skip')}
        </button>
        <button
          ref={fixButton}
          type="button"
          className="changelog-mark"
          aria-expanded={fixing}
          disabled={!written || rewriting}
          title={written ? undefined : t('entry.noText')}
          onClick={() => setFixing(open => !open)}
        >
          <PencilSquareIcon width={14} height={14} aria-hidden="true" />
          {t('entry.fix')}
        </button>
      </div>
    </li>
  );
}

/** The entry's words, saved when the field is left. An emptied field gets its words back. */
function EntryText({ entry, disabled, onChange }: {
  entry: ChangelogEntry;
  disabled: boolean;
  onChange: (change: ChangelogEntryChange) => void;
}) {
  const { t } = useTranslation('changelog');
  const [draft, setDraft] = useState(entry.text);
  const editing = useRef(false);
  // New words from the model replace the field's, but never under the user's hands.
  useEffect(() => { if (!editing.current) setDraft(entry.text); }, [entry.text]);

  const save = () => {
    editing.current = false;
    const text = draft.trim();
    if (!text || text === entry.text) setDraft(entry.text);
    else onChange({ commit: entry.commit, text });
  };
  return (
    <GrowingTextarea
      value={draft}
      disabled={disabled}
      minRows={1}
      maxLength={CHANGELOG_MAX_TEXT}
      className="changelog-text"
      aria-label={t('entry.text', { subject: entry.subject })}
      placeholder={t('entry.placeholder')}
      onFocus={() => { editing.current = true; }}
      onChange={event => setDraft(event.target.value)}
      onBlur={save}
      onKeyDown={event => {
        if (event.key !== 'Escape' || draft === entry.text) return;
        event.preventDefault();
        setDraft(entry.text);
      }}
    />
  );
}

/** What the model should do differently, in the user's words. They stay when it could not be reached. */
function FixForm({ busy, onRewrite, onCancel }: {
  busy: boolean;
  onRewrite: (instruction: string) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useTranslation('changelog');
  const id = useId();
  const field = useRef<HTMLDivElement>(null);
  const [instruction, setInstruction] = useState('');
  const [error, setError] = useState('');
  useEffect(() => { field.current?.querySelector('textarea')?.focus(); }, []);

  const rewrite = () => {
    if (busy || !instruction.trim()) return;
    setError('');
    onRewrite(instruction.trim()).catch((caught: unknown) => setError(messageOf(caught)));
  };
  return (
    <div ref={field} className="space-y-1.5 pt-1">
      <label htmlFor={id} className="board-label block">{t('fix.label')}</label>
      <GrowingTextarea
        id={id}
        value={instruction}
        readOnly={busy}
        minRows={2}
        maxLength={CHANGELOG_MAX_TEXT}
        className={FIELD}
        placeholder={t('fix.placeholder')}
        onChange={event => setInstruction(event.target.value)}
        onKeyDown={event => {
          if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) { event.preventDefault(); rewrite(); }
          if (event.key === 'Escape' && !busy) { event.preventDefault(); onCancel(); }
        }}
      />
      {error && <p role="alert" className="text-label text-state-error-fg">{error}</p>}
      <div className="flex gap-1.5">
        <Button variant="line" size="sm" disabled={busy || !instruction.trim()} onClick={rewrite}>
          {t(busy ? 'fix.rewriting' : 'fix.rewrite')}
        </Button>
        <Button variant="quiet" size="sm" disabled={busy} onClick={onCancel}>{t('fix.cancel')}</Button>
      </div>
    </div>
  );
}
