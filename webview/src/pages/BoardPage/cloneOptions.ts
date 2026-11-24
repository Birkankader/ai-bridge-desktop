import { useQueries } from '@tanstack/react-query';
import type { SelectOption } from '@/components/Select';
import { useBridge } from '@/hooks/useBridge';
import type { Project } from '@/hooks/useProjectsList';
import { MessageType, type BitbucketRepositoryAnswer } from '@/shared';
import type { PullRequestRef } from './useWork';

/** The project folders that are clones of the pull request's repository, by their git remotes. */
export function useCloneOptions(ref: PullRequestRef, projects: Project[], names: (project: Project) => string): SelectOption[] {
  const { send, isConnected } = useBridge();
  const answers = useQueries({
    queries: projects.map(project => ({
      queryKey: [MessageType.GET_BITBUCKET_REPOSITORY, 'board', project.path],
      enabled: isConnected,
      retry: false,
      staleTime: 5 * 60_000,
      queryFn: () => send<BitbucketRepositoryAnswer>(MessageType.GET_BITBUCKET_REPOSITORY, { workingDir: project.path }),
    })),
  });
  return projects
    .filter((_, index) => {
      const repository = answers[index]?.data?.repository;
      return repository?.projectKey === ref.projectKey && repository?.slug === ref.slug;
    })
    .map(project => ({ value: project.path, label: `${names(project)} · ${project.path}` }));
}
