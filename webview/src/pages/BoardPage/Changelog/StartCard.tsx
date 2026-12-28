import { useState } from 'react';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { ChangelogLanguage, ChangelogProject } from '@/shared';
import { messageOf } from '../useWork';
import { BranchField, LanguageField } from './fields';
import type { ChangelogSettingsChange } from './useChangelog';

/** What a project without a changelog shows: what following it means, and the two choices it needs. */
export function StartCard({ project, onStart }: {
  project: ChangelogProject;
  onStart: (change: ChangelogSettingsChange) => Promise<unknown>;
}) {
  const { t } = useTranslation('changelog');
  const [branch, setBranch] = useState(project.branch ?? '');
  const [language, setLanguage] = useState<ChangelogLanguage>(project.language);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const start = async () => {
    setBusy(true);
    setError('');
    try {
      await onStart({ following: true, branch, language });
    } catch (caught) {
      setError(messageOf(caught));
      setBusy(false);
    }
  };
  return (
    <section aria-labelledby="changelog-start" className="mx-auto mt-10 w-full max-w-xl space-y-4 px-4">
      <div className="space-y-2">
        <h2 id="changelog-start" className="text-base font-semibold text-text-primary">{t('start.title', { name: project.name })}</h2>
        <p className="text-body leading-relaxed text-text-secondary">{t('start.body')}</p>
        <p className="board-hint">{t('start.model')}</p>
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        <BranchField branches={project.branches} value={branch} onChange={setBranch} />
        <LanguageField value={language} onChange={setLanguage} />
      </div>
      {error && <p role="alert" className="board-note px-3 py-2 text-body" data-tone="blocked">{error}</p>}
      <Button variant="primary" size="lg" disabled={busy || !branch} onClick={() => void start()}>
        {t(busy ? 'start.starting' : 'start.start')}
      </Button>
    </section>
  );
}
