import { useMemo, useState } from 'react';
import { XMarkIcon } from '@heroicons/react/24/outline';
import toast from 'react-hot-toast';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import type { ChangelogEntry, ChangelogProject, ChangelogRelease } from '@/shared';
import { FIELD } from '../boardLook';
import { messageOf } from '../useWork';
import { countEntries, pageOf } from './entries';
import { Field, ParentField } from './fields';
import type { ChangelogActions } from './useChangelog';

/** The longest title Confluence takes. */
const MAX_TITLE = 255;

/**
 * The last look before a release's changelog goes to Confluence: the page as it will read, its
 * title and the page it goes under, which is asked for here the first time. Only this dialog's
 * button writes to Confluence. A release that was sent before updates its own page.
 */
export function SendChangelogDialog({ project, release, entries, actions, onClose }: {
  project: ChangelogProject;
  release: ChangelogRelease;
  entries: ChangelogEntry[];
  actions: Pick<ChangelogActions, 'updateSettings' | 'sendPage'>;
  onClose: () => void;
}) {
  const { t } = useTranslation('changelog');
  const sent = release.sent;
  const [title, setTitle] = useState(sent?.title ?? `${project.name} ${release.version ?? ''}`.trim());
  const [parent, setParent] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const page = useMemo(() => pageOf(entries), [entries]);
  const counts = useMemo(() => countEntries(entries), [entries]);
  const label = t(sent ? 'send.updateTitle' : 'send.title', { version: release.version });

  const send = async () => {
    setBusy(true);
    setError('');
    try {
      if (!project.parent) await actions.updateSettings({ parentAddress: parent.trim() });
      await actions.sendPage(title.trim());
      toast.success(t(sent ? 'send.updated' : 'send.done', { title: title.trim() }));
      onClose();
    } catch (caught) {
      setError(messageOf(caught));
      setBusy(false);
    }
  };

  return (
    <Dialog label={label} onClose={onClose} className="flex !max-h-full w-[min(680px,100%)] flex-col">
      <form className="board-dialog" onSubmit={event => { event.preventDefault(); void send(); }}>
        <header className="board-dialog__head">
          <h2 className="board-dialog__title min-w-0 flex-1">{label}</h2>
          <button type="button" onClick={onClose} aria-label={t('close')} title={t('close')} className={ICON_BUTTON_CLASS}>
            <XMarkIcon width={16} height={16} aria-hidden="true" />
          </button>
        </header>
        <div className="board-dialog__body space-y-4">
          <Field
            label={t('send.titleField')}
            hint={project.parent ? t('send.under', { title: project.parent.title, space: project.parent.space }) : undefined}
          >
            {id => <input id={id} value={title} maxLength={MAX_TITLE} onChange={event => setTitle(event.target.value)} className={FIELD} />}
          </Field>
          {!project.parent && <ParentField value={parent} onChange={setParent} />}
          <section aria-label={t('send.preview')} className="changelog-page" data-changelog-page="">
            {page.map(group => (
              <div key={group.kind}>
                <h3>{t(`headings.${group.kind}`)}</h3>
                <ul>
                  {group.entries.map(entry => (
                    <li key={entry.commit}>
                      {entry.text}
                      {entry.issues.length > 0 && <span className="text-text-tertiary"> ({entry.issues.join(', ')})</span>}
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </section>
          {counts.skip > 0 && <p className="board-hint">{t('send.leftOut', { count: counts.skip })}</p>}
          {error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-body" data-tone="blocked">{error}</p>}
        </div>
        <div className="board-dialog__foot justify-end">
          <Button variant="quiet" size="lg" onClick={onClose}>{t('cancel')}</Button>
          <Button variant="primary" size="lg" type="submit" disabled={busy || !title.trim() || (!project.parent && !parent.trim())}>
            {t(busy ? 'send.sending' : sent ? 'send.update' : 'send.send')}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
