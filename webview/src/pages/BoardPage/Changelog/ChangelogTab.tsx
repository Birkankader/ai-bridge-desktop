import { useMemo, useState } from 'react';
import { ArrowPathIcon, ArrowTopRightOnSquareIcon, Cog6ToothIcon } from '@heroicons/react/24/outline';
import { getAdapter } from '@/adapters';
import { useChatDir } from '@/components/AppShell/RailModeSwitch';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Select } from '@/components/Select';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useAtlassianConnections } from '@/hooks/useAtlassianConnections';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { isSameWorkingDir, UNRELEASED, type ChangelogRelease } from '@/shared';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { LoadingStatus, PullRequestRowSkeleton } from '../BoardSkeletons';
import { useRefreshOnReturn } from '../useRefreshOnReturn';
import { messageOf } from '../useWork';
import { ChangelogSettingsDialog } from './ChangelogSettingsDialog';
import { countEntries, projectToShow, releaseOf, sendBlock, suggestedMarks, unwrittenCommits } from './entries';
import { EntryRow } from './EntryRow';
import { SendChangelogDialog } from './SendChangelogDialog';
import { StartCard } from './StartCard';
import { CHANGELOG_QUERY_KEYS, useChangelog, useChangelogProjects } from './useChangelog';

const PROJECT_STORAGE_KEY = 'aibridge:changelogProject';

function readProject(): string | null {
  try { return localStorage.getItem(PROJECT_STORAGE_KEY); } catch { return null; }
}

function writeProject(folder: string) {
  try { localStorage.setItem(PROJECT_STORAGE_KEY, folder); } catch { /* The next visit starts at the usual project. */ }
}

/**
 * The changelog of a project, release by release. The app writes an entry soon after each
 * development lands on the followed branch, so by the time a release is made its changelog is
 * there to be read: the user marks each entry to be sent or left out, has one written again in
 * other words, and sends the approved ones to Confluence as one page.
 */
export function ChangelogTab() {
  const { t, i18n } = useTranslation('changelog');
  const windowFolder = useWorkingDirOrNull()?.workingDirectory ?? null;
  const chatDir = useChatDir();
  const { projects, projectMeta, isLoading } = useProjectsList();
  const followed = useChangelogProjects();
  const [picked, setPicked] = useState<string | null>(null);
  const [release, setRelease] = useState<string | null>(null);
  const [dialog, setDialog] = useState<'settings' | 'send' | null>(null);

  const kept = useMemo(() => followed.data?.projects ?? [], [followed.data]);
  const options = useMemo(() => [
    ...kept.map(project => ({ value: project.folder, label: project.name, title: project.folder })),
    ...projects
      .filter(project => !kept.some(each => isSameWorkingDir(each.folder, project.path)))
      .map(project => ({ value: project.path, label: displayNameOf(project, projectMeta), title: project.path })),
  ], [kept, projects, projectMeta]);
  // Where the window is tells which project is meant only once the kept ones are known.
  const settled = followed.data !== undefined || followed.isError;
  const folder = settled
    ? projectToShow({
      picked,
      here: windowFolder && !(chatDir && isSameWorkingDir(windowFolder, chatDir)) ? windowFolder : null,
      last: readProject(),
      followed: kept.map(project => project.folder),
      others: projects.map(project => project.path),
    })
    : null;

  const changelog = useChangelog(folder, release);
  const { query } = changelog;
  useRefreshOnReturn(CHANGELOG_QUERY_KEYS, folder !== null);
  const confluence = useAtlassianConnections().data?.confluence;
  const connected = Boolean(confluence?.url && confluence.hasToken);

  const view = query.data;
  const project = view?.project ?? null;
  const shown = releaseOf(view);
  const entries = useMemo(() => view?.entries ?? [], [view]);
  const counts = useMemo(() => countEntries(entries), [entries]);
  const suggested = useMemo(() => suggestedMarks(entries), [entries]);
  const unwritten = useMemo(() => unwrittenCommits(entries), [entries]);
  const block = sendBlock(shown, counts, connected);

  const pickProject = (next: string) => {
    setPicked(next);
    setRelease(null);
    writeProject(next);
  };
  const releaseLabel = (each: ChangelogRelease) => [
    each.version ?? t('unreleased'),
    each.date ? new Date(each.date).toLocaleDateString(i18n.language) : null,
    each.sent ? t('release.sentMark') : null,
  ].filter(Boolean).join(' · ');

  if (settled && !isLoading && folder === null) {
    return (
      <div className="mx-auto mt-16 max-w-md space-y-2 px-4 text-center">
        <h2 className="text-base font-semibold text-text-primary">{t('noProject.title')}</h2>
        <p className="text-body text-text-secondary">{t('noProject.body')}</p>
      </div>
    );
  }

  // The window's folder may be one the projects list does not have.
  const projectOptions = folder && !options.some(option => isSameWorkingDir(option.value, folder))
    ? [{ value: folder, label: project?.name ?? folder, title: folder }, ...options]
    : options;
  const projectValue = projectOptions.find(option => folder !== null && isSameWorkingDir(option.value, folder))?.value ?? '';
  // What is on screen while another release is read belongs to the one before.
  const reading = !settled || query.isPending || query.isPlaceholderData;

  return (
    <>
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-4 pt-3" data-changelog-tools="">
        <Select
          value={projectValue}
          options={projectOptions}
          onChange={pickProject}
          ariaLabel={t('project')}
          className="board-query h-[34px] min-w-[180px] max-w-[320px] px-2.5 text-label text-text-primary"
        />
        {project?.following && view?.releases && (
          <Select
            value={release ?? view.release ?? UNRELEASED}
            options={view.releases.map(each => ({ value: each.key, label: releaseLabel(each) }))}
            onChange={setRelease}
            ariaLabel={t('release.label')}
            className="board-query h-[34px] min-w-[200px] px-2.5 text-label text-text-primary"
          />
        )}
        <span className="flex-1" />
        {project?.following && (
          <>
            <button
              type="button"
              className={ICON_BUTTON_CLASS}
              disabled={changelog.refreshing}
              onClick={() => void changelog.refresh()}
              aria-label={t('refresh')}
              title={t('refresh')}
            >
              <ArrowPathIcon width={16} height={16} className={changelog.refreshing ? 'motion-safe:animate-spin' : undefined} aria-hidden="true" />
            </button>
            <button type="button" className={ICON_BUTTON_CLASS} onClick={() => setDialog('settings')} aria-label={t('settings.open')} title={t('settings.open')}>
              <Cog6ToothIcon width={16} height={16} aria-hidden="true" />
            </button>
            <Button variant="primary" size="lg" disabled={reading || block !== null} onClick={() => setDialog('send')}>
              {t(shown?.sent ? 'release.sendAgain' : 'release.send')}
            </Button>
          </>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4" data-changelog-body="">
        {query.isError ? (
          <p role="alert" className="board-note mx-auto max-w-[960px] whitespace-pre-wrap px-3 py-2 text-body" data-tone="blocked">{messageOf(query.error)}</p>
        ) : project && !project.following ? (
          <StartCard key={project.id} project={project} onStart={changelog.updateSettings} />
        ) : (
          <div className="mx-auto max-w-[960px] space-y-3">
            {project?.problem && (
              <Notice text={project.problem} action={t('settings.open')} onAction={() => setDialog('settings')} tone="blocked" />
            )}
            {project && !project.problem && view?.releases?.length === 1 && (
              <Notice text={t('noRelease')} action={t('settings.open')} onAction={() => setDialog('settings')} tone="caution" />
            )}
            {project && confluence && !connected && (
              <Notice
                text={t('notConnected')}
                action={t('connect')}
                onAction={() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS, { settingId: 'confluence-connection' })}
              />
            )}
            {reading ? (
              <>
                <LoadingStatus text={t('loading')} />
                {[0, 1, 2].map(index => <PullRequestRowSkeleton key={index} index={index} />)}
              </>
            ) : shown && (
              <section aria-labelledby="changelog-release">
                <header className="flex flex-wrap items-end gap-x-4 gap-y-2 pb-3">
                  <div className="min-w-0 flex-1 space-y-0.5">
                    <h2 id="changelog-release" className="text-base font-semibold text-text-primary">{shown.version ?? t('unreleased')}</h2>
                    <p className="text-label text-text-secondary" data-changelog-counts="">
                      {[
                        t('counts.developments', { count: shown.count }),
                        counts.undecided > 0 ? t('counts.undecided', { count: counts.undecided }) : null,
                        counts.send > 0 ? t('counts.send', { count: counts.send }) : null,
                        counts.skip > 0 ? t('counts.skip', { count: counts.skip }) : null,
                      ].filter(Boolean).join(' · ')}
                    </p>
                    {shown.sent ? (
                      <p className="flex flex-wrap items-center gap-x-2 text-label text-text-secondary">
                        <span>{t('release.sent', { title: shown.sent.title, date: new Date(shown.sent.sentAt).toLocaleString(i18n.language, { dateStyle: 'medium', timeStyle: 'short' }) })}</span>
                        <Button variant="quiet" size="sm" onClick={() => { void getAdapter().openUrl(shown.sent!.url).catch(() => undefined); }}>
                          {t('release.open')}
                          <ArrowTopRightOnSquareIcon width={13} height={13} aria-hidden="true" />
                        </Button>
                      </p>
                    ) : block && block !== 'notConnected' && shown.count > 0 && (
                      <p className="board-hint">{t(`block.${block}`)}</p>
                    )}
                    {shown.leftOut > 0 && <p className="board-hint">{t('release.leftOut', { count: shown.leftOut })}</p>}
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    {unwritten.length > 0 && (
                      <Button variant="line" onClick={() => changelog.write(unwritten)}>{t('release.write', { count: unwritten.length })}</Button>
                    )}
                    {suggested.length > 0 && (
                      <Button variant="line" title={t('release.suggestedHint')} onClick={() => changelog.update(suggested)}>
                        {t('release.suggested', { count: suggested.length })}
                      </Button>
                    )}
                  </div>
                </header>
                {entries.length === 0
                  ? <p className="py-10 text-center text-body text-text-secondary">{t(shown.key === UNRELEASED ? 'empty.unreleased' : 'empty.release')}</p>
                  : (
                    <ul className="changelog-list">
                      {entries.map(entry => (
                        <EntryRow
                          key={entry.commit}
                          entry={entry}
                          onChange={change => changelog.update([change])}
                          onWrite={() => changelog.write([entry.commit])}
                          onRevise={instruction => changelog.revise(entry.commit, instruction)}
                        />
                      ))}
                    </ul>
                  )}
              </section>
            )}
          </div>
        )}
      </div>
      {dialog === 'settings' && project && (
        <ChangelogSettingsDialog
          project={project}
          onSave={changelog.updateSettings}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === 'send' && project && shown && (
        <SendChangelogDialog project={project} release={shown} entries={entries} actions={changelog} onClose={() => setDialog(null)} />
      )}
    </>
  );
}

function Notice({ text, action, onAction, tone }: { text: string; action: string; onAction: () => void; tone?: 'blocked' | 'caution' }) {
  return (
    <div role="status" className="board-note flex flex-wrap items-center gap-2 py-1.5 pe-1.5 ps-3 text-body" data-tone={tone}>
      <span className="min-w-0 flex-1">{text}</span>
      <Button variant="line" onClick={onAction}>{action}</Button>
    </div>
  );
}
