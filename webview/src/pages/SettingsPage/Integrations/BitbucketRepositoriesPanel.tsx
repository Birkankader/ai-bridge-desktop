import { useQuery } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { displayNameOf, useProjectsList, type Project } from '@/hooks/useProjectsList';
import { MessageType, type BitbucketRepositoryAnswer } from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';
import { useAtlassianConnections } from './AtlassianConnectionPanel';

/** One project folder and the Bitbucket repository its git remotes point at. */
function RepositoryLine({ project, name, server }: { project: Project; name: string; server: string }) {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const query = useQuery({
    // The server address is part of the key: another server is another answer.
    queryKey: [MessageType.GET_BITBUCKET_REPOSITORY, server, project.path],
    enabled: isConnected,
    retry: false,
    queryFn: () => send<BitbucketRepositoryAnswer>(MessageType.GET_BITBUCKET_REPOSITORY, { workingDir: project.path }),
  });
  const answer = query.data;
  const repository = answer?.repository;
  let state: string;
  let tone = 'text-text-tertiary';
  if (query.isPending) {
    state = t('integrations.repositoryLooking');
  } else if (query.isError) {
    state = query.error instanceof Error ? query.error.message : String(query.error);
    tone = 'text-state-warning-fg';
  } else if (!repository) {
    state = t('integrations.repositoryNone');
  } else {
    state = `${repository.projectKey}/${repository.slug}`;
    tone = 'text-text-primary';
  }
  return (
    <li className="flex items-baseline justify-between gap-3 py-1.5 text-sm" title={project.path}>
      <span className="min-w-0 truncate text-text-secondary">{name}</span>
      <span className="flex min-w-0 flex-col items-end">
        <span className={`truncate ${tone}`}>{state}</span>
        {answer?.error && <span className="line-clamp-2 text-xs text-state-warning-fg" title={answer.error}>{answer.error}</span>}
      </span>
    </li>
  );
}

/**
 * Which of the user's project folders are clones of a repository on the Bitbucket server, read
 * from their git remotes. The board opens pull requests from these folders.
 */
export function BitbucketRepositoriesPanel() {
  const { t } = useTranslation('settings');
  const connections = useAtlassianConnections().data;
  const server = connections?.bitbucket.url ?? null;
  const { projects, projectMeta, isLoading } = useProjectsList(Boolean(server));
  return (
    <SettingSection title={t('integrations.repositories')} description={t('integrations.repositoriesDescription')}>
      {!server
        ? <p className="py-1 text-sm text-text-tertiary">{t('integrations.repositoriesNeedServer')}</p>
        : isLoading
          ? <p className="py-1 text-sm text-text-tertiary">{t('integrations.repositoryLooking')}</p>
          : projects.length === 0
            ? <p className="py-1 text-sm text-text-tertiary">{t('integrations.repositoriesNoProjects')}</p>
            : <ul className="divide-y divide-border-default">
              {projects.map(project =>
                <RepositoryLine
                  key={project.path}
                  project={project}
                  name={displayNameOf(project, projectMeta)}
                  server={server}
                />)}
            </ul>}
    </SettingSection>
  );
}
