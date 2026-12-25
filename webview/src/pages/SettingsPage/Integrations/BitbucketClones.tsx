import { useQueries } from '@tanstack/react-query';
import { useAtlassianConnections } from '@/hooks/useAtlassianConnections';
import { useBridge } from '@/hooks/useBridge';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { MessageType, type BitbucketRepositoryAnswer } from '@/shared';
import { useTranslation } from '@/i18n';
import { Detail, DetailList, ItemFold } from '../common';

/** Git's words for a folder it does not know: that project is no clone, and nothing failed. */
const NOT_GIT = /not a git repository/i;

/**
 * Which of the user's project folders are clones of a repository on the Bitbucket server, one
 * closed line of its box: the Board opens pull requests from these folders.
 */
export function BitbucketClones() {
  const { t } = useTranslation('settings');
  const server = useAtlassianConnections().data?.bitbucket.url;
  if (!server) return null;
  return (
    <div className="py-2">
      <ItemFold summary={<span className="min-w-0 text-label text-text-secondary">{t('integrations.clones')}</span>}>
        <CloneList server={server} />
      </ItemFold>
    </div>
  );
}

/** On screen only while the line is open, so neither the projects nor their remotes are read before. */
function CloneList({ server }: { server: string }) {
  const { t } = useTranslation(['settings', 'projectSelector']);
  const { send, isConnected } = useBridge();
  const { projects, projectMeta, isLoading, loadFailed } = useProjectsList();
  const answers = useQueries({
    queries: projects.map(project => ({
      // The server address is part of the key: another server is another answer.
      queryKey: [MessageType.GET_BITBUCKET_REPOSITORY, server, project.path],
      enabled: isConnected,
      retry: false,
      queryFn: () => send<BitbucketRepositoryAnswer>(MessageType.GET_BITBUCKET_REPOSITORY, { workingDir: project.path }),
    })),
  });

  const clones: JSX.Element[] = [];
  const failures: string[] = [];
  projects.forEach((project, index) => {
    const { data, error } = answers[index];
    const name = displayNameOf(project, projectMeta);
    if (data?.repository) {
      clones.push(<Detail key={project.path} label={name} hint={project.path}>
        {data.repository.projectKey}/{data.repository.slug}
        {data.error && <span className="line-clamp-2 text-state-warning-fg" title={data.error}>{data.error}</span>}
      </Detail>);
    } else if (error && !NOT_GIT.test(error.message)) {
      failures.push(`${name}: ${error.message}`);
    }
  });
  const looking = isLoading || answers.some(answer => answer.isPending);
  const words = 'm-0 mt-2 text-label text-text-tertiary';

  if (loadFailed) return <p role="alert" className={words}>{t('projectSelector:errors.loadFailed')}</p>;
  return <>
    <DetailList>{clones}</DetailList>
    {looking && <p role="status" className={words}>{t('integrations.clonesLooking')}</p>}
    {!looking && clones.length === 0 && <p className={words}>{t('integrations.clonesNone')}</p>}
    {!looking && failures.length > 0 && <p className={words} title={failures.join('\n')}>
      {t('integrations.clonesFailed', { count: failures.length })}
    </p>}
  </>;
}
