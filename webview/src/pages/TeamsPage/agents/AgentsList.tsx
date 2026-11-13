import { useTranslation } from '@/i18n';
import type { NativeAgent, NativeBudget, NativeTeamTemplate } from '@/shared';
import { BudgetLine, budgetWords } from '../BudgetLine';
import { primaryButton, quietButton } from '../styles';
import { AgentCard, sourceOf } from './AgentCard';
import { teamsNaming } from './agentRules';

interface Props {
  agents: NativeAgent[];
  teams: NativeTeamTemplate[];
  budget?: NativeBudget;
  toggling: string | null;
  busy: boolean;
  onCreate: () => void;
  onImport: () => void;
  onToggle: (agent: NativeAgent, enabled: boolean) => void;
  onEdit: (agent: NativeAgent) => void;
  onDuplicate: (agent: NativeAgent) => void;
  onDelete: (agent: NativeAgent) => void;
}

/** The intro, New agent and Import, the budget line and a card per agent. */
export function AgentsList({ agents, teams, budget, toggling, busy, onCreate, onImport, onToggle, onEdit, onDuplicate, onDelete }: Props) {
  const { t } = useTranslation('teams');
  const actions = (
    <div className="flex flex-wrap items-center gap-2">
      <button type="button" disabled={busy} onClick={onCreate} className={primaryButton}>{t('agents.new')}</button>
      <button type="button" disabled={busy} onClick={onImport} className={quietButton}>{t('agents.import')}</button>
    </div>
  );
  if (agents.length === 0) {
    return (
      <section data-agents-empty className="space-y-3 rounded-[10px] border border-dashed border-border-default p-4">
        <h2 className="m-0 text-title font-semibold text-text-primary">{t('agents.empty.title')}</h2>
        <p className="m-0 text-sm text-text-secondary">{t('agents.intro')}</p>
        {actions}
      </section>
    );
  }
  return (
    <>
      <div className="flex flex-wrap items-start gap-3">
        <p className="m-0 min-w-0 flex-1 basis-64 text-sm text-text-secondary">{t('agents.intro')}</p>
        {actions}
      </div>
      {budget && <BudgetLine budget={budget} label={t('agents.budget', budgetWords(budget))} over={agents.some(agent => agent.overBudget)} />}
      <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(min(100%,22rem),1fr))] gap-3 p-0">
        {agents.map(agent => (
          <AgentCard
            key={agent.name}
            agent={agent}
            teams={teamsNaming(teams, agent.name)}
            toggling={toggling === agent.name}
            busy={busy}
            onToggle={(enabled) => onToggle(agent, enabled)}
            onEdit={() => onEdit(agent)}
            onDuplicate={() => onDuplicate(agent)}
            onDelete={sourceOf(agent) === 'user' ? () => onDelete(agent) : undefined}
          />
        ))}
      </ul>
    </>
  );
}
