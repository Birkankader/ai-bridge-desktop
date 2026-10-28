import { lazy, Suspense } from 'react';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';

/**
 * The dialog is loaded the first time it opens: it brings the project list, the
 * command-line builder and the folder dialog hookup, which most sessions never use.
 */
const WorkspaceDialog = lazy(() => import('./WorkspaceDialog').then((module) => ({ default: module.WorkspaceDialog })));

/**
 * The workspace dialog, mounted once in the app shell. Draws nothing until
 * something asks for it through the workspaces context (the Projects page, the
 * project picker), and nothing where there is no workspaces provider.
 */
export function WorkspaceDialogHost() {
  const workspaces = useWorkspacesOrNull();
  const request = workspaces?.dialog;
  if (!workspaces || !request) return null;
  return (
    <Suspense fallback={null}>
      <WorkspaceDialog
        key={request.mode === 'edit' ? `edit:${request.workspaceId}` : 'create'}
        request={request}
        onClose={workspaces.closeDialog}
      />
    </Suspense>
  );
}
