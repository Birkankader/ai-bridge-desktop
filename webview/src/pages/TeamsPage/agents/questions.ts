import type { ConfirmOptions } from '@/components/ConfirmDialog/useConfirmDialog';
import type { NativeAgentDetail, NativeTeamRef } from '@/shared';

type Translate = (key: string, options?: Record<string, unknown>) => string;

const teamNames = (teams: NativeTeamRef[]) => teams.map(team => team.name).join(', ');

/**
 * Deleting an agent of the user's. It names the teams that name it (they keep the name and show it
 * as off) and, for a copy of the app's or a plugin's agent, says that one is used again: for the
 * app's, the question is "Restore the app's version".
 */
export function deleteQuestion(t: Translate, detail: NativeAgentDetail): ConfirmOptions {
  const restoresApp = detail.replaces?.source === 'app';
  const parts = [
    detail.replaces === null
      ? t('agents.delete.message')
      : detail.replaces.source === 'app'
        ? t('agents.restore.message')
        : t('agents.delete.restoresPlugin', { plugin: detail.replaces.plugin }),
  ];
  if (detail.teams.length > 0) parts.push(t('agents.delete.teams', { count: detail.teams.length, teams: teamNames(detail.teams) }));
  return {
    title: restoresApp ? t('agents.restore.title', { name: detail.name }) : t('agents.delete.title', { name: detail.name }),
    message: parts.join(' '),
    confirmLabel: restoresApp ? t('agents.restore.confirm') : t('agents.delete.confirm'),
    variant: 'danger',
  };
}

/** Renaming an agent that team templates name: they follow, and the question says which. */
export function renameQuestion(t: Translate, detail: NativeAgentDetail, to: string): ConfirmOptions {
  return {
    title: t('agents.rename.title', { from: detail.name, to }),
    message: t('agents.rename.message', { count: detail.teams.length, teams: teamNames(detail.teams), to }),
    confirmLabel: t('agents.rename.confirm'),
  };
}

/** Leaving an editor with unsaved changes. */
export function leaveQuestion(t: Translate): ConfirmOptions {
  return {
    title: t('agents.leave.title'),
    message: t('agents.leave.message'),
    confirmLabel: t('agents.leave.confirm'),
    cancelLabel: t('agents.leave.stay'),
    variant: 'danger',
  };
}
