import { useQueries } from '@tanstack/react-query';
import type { SelectOption } from '@/components/Select';
import { useBridge } from '@/hooks/useBridge';
import type { Project } from '@/hooks/useProjectsList';
import { MessageType, type BitbucketRepositoryAnswer, type BitbucketRepositoryRef } from '@/shared';
import type { PullRequestRef } from './useWork';

/**
 * Whether a folder's repository (read from its git remotes) is the pull request's. Bitbucket's
 * clone addresses spell the project key in lower case (`/scm/prj/app.git`) where the API says
 * `PRJ`, so case does not count, as in the core.
 */
export function isCloneOf(repository: BitbucketRepositoryRef | null | undefined, ref: { projectKey: string; slug: string }): boolean {
  return !!repository
    && repository.projectKey.toLowerCase() === ref.projectKey.toLowerCase()
    && repository.slug.toLowerCase() === ref.slug.toLowerCase();
}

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
    .filter((_, index) => isCloneOf(answers[index]?.data?.repository, ref))
    .map(project => ({ value: project.path, label: `${names(project)} · ${project.path}` }));
}
