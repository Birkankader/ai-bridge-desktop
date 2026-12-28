import { useState } from 'react';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Dialog } from '@/components/Dialog';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import type { ChangelogProject } from '@/shared';
import { FIELD } from '../boardLook';
import { messageOf } from '../useWork';
import { BranchField, Field, LanguageField, ParentField } from './fields';
import type { ChangelogSettingsChange } from './useChangelog';

/**
 * How one project's changelog is kept: whether new developments get an entry by themselves, the
 * branch, the language, the Confluence page the releases go under and, for a project whose release
 * commits read in a way of their own, how they do. Saved together, as the core checks the page.
 */
export function ChangelogSettingsDialog({ project, onSave, onClose }: {
  project: ChangelogProject;
  onSave: (change: ChangelogSettingsChange) => Promise<unknown>;
  onClose: () => void;
}) {
  const { t } = useTranslation('changelog');
  const [following, setFollowing] = useState(project.following);
  const [branch, setBranch] = useState(project.branch ?? '');
  const [language, setLanguage] = useState(project.language);
  const [parent, setParent] = useState(project.parent?.url ?? '');
  const [pattern, setPattern] = useState(project.releasePattern ?? '');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const save = async () => {
    const change: ChangelogSettingsChange = {};
    if (following !== project.following) change.following = following;
    if (branch && branch !== project.branch) change.branch = branch;
    if (language !== project.language) change.language = language;
    if (parent.trim() !== (project.parent?.url ?? '')) change.parentAddress = parent.trim() || null;
    if (pattern.trim() !== (project.releasePattern ?? '')) change.releasePattern = pattern.trim() || null;
    if (Object.keys(change).length === 0) { onClose(); return; }
    setBusy(true);
    setError('');
    try {
      await onSave(change);
      onClose();
    } catch (caught) {
      setError(messageOf(caught));
      setBusy(false);
    }
  };

  return (
    <Dialog label={t('settings.title', { name: project.name })} onClose={onClose} className="flex !max-h-full w-[min(560px,100%)] flex-col">
      <form className="board-dialog" onSubmit={event => { event.preventDefault(); void save(); }}>
        <header className="board-dialog__head">
          <h2 className="board-dialog__title min-w-0 flex-1">{t('settings.title', { name: project.name })}</h2>
          <button type="button" onClick={onClose} aria-label={t('close')} title={t('close')} className={ICON_BUTTON_CLASS}>
            <XMarkIcon width={16} height={16} aria-hidden="true" />
          </button>
        </header>
        <div className="board-dialog__body space-y-5">
          <div className="flex items-start gap-4">
            <div className="min-w-0 flex-1 space-y-1">
              <p className="text-body font-medium text-text-primary">{t('settings.following')}</p>
              <p className="board-hint">{t('settings.followingHint')}</p>
            </div>
            <ToggleSwitch checked={following} onChange={setFollowing} ariaLabel={t('settings.following')} />
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            <BranchField branches={project.branches} value={branch} onChange={setBranch} />
            <LanguageField value={language} onChange={setLanguage} />
          </div>
          <ParentField
            value={parent}
            onChange={setParent}
            hint={project.parent && parent === project.parent.url
              ? t('fields.parentIs', { title: project.parent.title, space: project.parent.space })
              : undefined}
          />
          <Field label={t('settings.pattern')} hint={t('settings.patternHint', { version: '{version}' })}>
            {id => (
              <input
                id={id}
                value={pattern}
                maxLength={200}
                onChange={event => setPattern(event.target.value)}
                placeholder="chore: version {version}"
                className={FIELD}
                data-code=""
                dir="ltr"
                spellCheck={false}
              />
            )}
          </Field>
          {error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-body" data-tone="blocked">{error}</p>}
        </div>
        <div className="board-dialog__foot justify-end">
          <Button variant="quiet" size="lg" onClick={onClose}>{t('cancel')}</Button>
          <Button variant="primary" size="lg" type="submit" disabled={busy}>{t(busy ? 'settings.saving' : 'settings.save')}</Button>
        </div>
      </form>
    </Dialog>
  );
}
