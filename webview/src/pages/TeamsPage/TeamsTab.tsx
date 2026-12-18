import { useNavigate, useLocation } from 'react-router-dom';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useStartTeamChat } from '@/hooks/useStartTeamChat';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeTeamTemplate } from '@/shared';
import { Route, parseTeamIdFromPath, routeToPath, teamToPath, withWorkingDir } from '@/router/routes';
import { TeamEditor } from './TeamEditor';
import { TeamsList } from './TeamsList';
import { freeName } from './teamNames';
import { useTeamTemplates } from './useTeamTemplates';
import { Button } from '@/components/Button';

/**
 * The Teams tab: the list of teams (with New team) and, at `teams/<id>`, one team's editor. Both
 * read one list from the core, so moving between them asks for nothing again.
 */
export function TeamsTab() {
  const { t } = useTranslation('teams');
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const teamId = parseTeamIdFromPath(pathname);
  const teams = useTeamTemplates();
  const { block: startBlock, start } = useStartTeamChat();
  const { confirm, confirmDialog } = useConfirmDialog();
  const { list, enabled, agents, error, busy, isConnected } = teams;
  const templates = list?.templates ?? [];
  const current = teamId ? templates.find(template => template.id === teamId) : undefined;

  const toList = () => navigate(withWorkingDir(routeToPath(Route.TEAMS)));
  const toEditor = (id: string) => navigate(withWorkingDir(teamToPath(id)));

  const create = async () => {
    const name = freeName(templates, t('newName'));
    if (!await confirm({
      title: t('new'),
      message: t('createNotice', { name }),
      confirmLabel: t('createTeam'),
    })) return;
    const result = await teams.run(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, { name, agents: [] });
    if (result.template) toEditor(result.template.id);
  };
  const duplicate = (template: NativeTeamTemplate) => {
    // The copy is a team of its own with its own id, so its default look is its own too; a look the
    // team chose goes with it.
    void teams.run(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, {
      name: freeName(templates, t('copyName', { name: template.name })),
      description: template.description,
      agents: template.agents,
      maxParallel: template.maxParallel,
      plan: template.plan,
      ...(template.color ? { color: template.color } : {}),
      ...(template.icon ? { icon: template.icon } : {}),
    });
  };
  const remove = async (template: NativeTeamTemplate) => {
    const sure = await confirm({
      title: t('delete.title', { name: template.name }),
      message: t('delete.message'),
      confirmLabel: t('delete.confirm'),
      variant: 'danger',
    });
    if (sure) void teams.run(MessageType.DELETE_NATIVE_TEAM_TEMPLATE, { id: template.id });
  };

  let body;
  if (!isConnected || !list) {
    body = error ? null : <p role="status" className="m-0 text-sm text-text-secondary">{t('loading')}</p>;
  } else if (teamId && !current) {
    body = (
      <div className="space-y-3">
        <p role="status" className="m-0 text-sm text-text-secondary">{t('editor.missing')}</p>
        <Button variant="line" onClick={toList}>{t('editor.back')}</Button>
      </div>
    );
  } else if (current) {
    body = <TeamEditor key={current.id} template={current} teams={teams} onBack={toList} onStart={start} startBlock={startBlock} />;
  } else {
    body = (
      <TeamsList
        templates={templates}
        enabled={enabled}
        agents={agents}
        busy={busy}
        onCreate={() => { void create(); }}
        onEdit={(template) => toEditor(template.id)}
        onDuplicate={duplicate}
        onDelete={(template) => { void remove(template); }}
        onStart={start}
        startBlock={startBlock}
      />
    );
  }

  return (
    <>
      {list?.notice && <p role="status" className="m-0 text-sm text-state-warning-fg">{list.notice}</p>}
      {error && <p role="status" data-teams-error className="m-0 text-sm text-state-error-fg">{error}</p>}
      {body}
      {confirmDialog}
    </>
  );
}
