import { Route, routeToPath, withWorkingDir, withWorkspace } from '@/router/routes';
import type { Workspace } from './types';

/**
 * Where choosing [workspace] leads: a new chat in its main project, in the
 * workspace's context (`?workingDir=<main>&workspace=<id>`), so the rail lists
 * the workspace's chats and a new chat starts in it.
 */
export function workspaceHref(workspace: Pick<Workspace, 'id' | 'mainProject'>): string {
  return withWorkspace(withWorkingDir(routeToPath(Route.NEW_SESSION), workspace.mainProject), workspace.id);
}
