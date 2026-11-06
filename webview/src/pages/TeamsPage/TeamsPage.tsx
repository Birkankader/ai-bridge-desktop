import { useNavigate, useLocation } from 'react-router-dom';
import { UpdateBanner } from '@/components/AppUpdate/UpdateBanner';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useStaticDocumentTitle } from '@/hooks';
import { useStartTeamChat } from '@/hooks/useStartTeamChat';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeTeamTemplate } from '@/shared';
import { Route, ROUTE_META, parseTeamIdFromPath, routeToPath, teamToPath, withWorkingDir } from '@/router/routes';
import { TeamEditor } from './TeamEditor';
import { TeamsHeader } from './TeamsHeader';
import { TeamsList } from './TeamsList';
import { freeName } from './teamNames';
import { useTeamTemplates } from './useTeamTemplates';
import { quietButton } from './styles';

/**
 * The Teams page, a page of the app shell like settings but not one: teams are used, not set up. The
 * list of teams (with New team) and, at `teams/<id>`, one team's editor. Both read one list from the
 * core, so moving between them asks for nothing again. Global: it opens with no project.
 */
export function TeamsPage() {
  const { t } = useTranslation('teams');
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const teamId = parseTeamIdFromPath(pathname);
  const teams = useTeamTemplates();
  const { block: startBlock, start } = useStartTeamChat();
  const { confirm, confirmDialog } = useConfirmDialog();
  const { list, enabled, error, busy, isConnected } = teams;
  const templates = list?.templates ?? [];
  const current = teamId ? templates.find(template => template.id === teamId) : undefined;
  useStaticDocumentTitle(ROUTE_META[Route.TEAMS].label);

  const toList = () => navigate(withWorkingDir(routeToPath(Route.TEAMS)));
  const toEditor = (id: string) => navigate(withWorkingDir(teamToPath(id)));

  const create = async () => {
    const result = await teams.run(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, { name: freeName(templates, t('newName')), agents: [] });
    if (result.template) toEditor(result.template.id);
  };
  const duplicate = (template: NativeTeamTemplate) => {
    void teams.run(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, {
      name: freeName(templates, t('copyName', { name: template.name })),
      description: template.description,
      agents: template.agents,
      maxParallel: template.maxParallel,
      plan: template.plan,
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
        <button type="button" onClick={toList} className={quietButton}>{t('editor.back')}</button>
      </div>
    );
  } else if (current) {
    body = <TeamEditor key={current.id} template={current} teams={teams} onBack={toList} />;
  } else {
    body = (
      <TeamsList
        templates={templates}
        enabled={enabled}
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
    <div className="flex h-full flex-col bg-surface-base">
      <TeamsHeader />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <UpdateBanner />
        <div className="mx-auto w-full max-w-3xl space-y-4 px-4 py-5">
          {list?.notice && <p role="status" className="m-0 text-sm text-state-warning-fg">{list.notice}</p>}
          {error && <p role="status" data-teams-error className="m-0 text-sm text-state-error-fg">{error}</p>}
          {body}
        </div>
      </div>
      {confirmDialog}
    </div>
  );
}
