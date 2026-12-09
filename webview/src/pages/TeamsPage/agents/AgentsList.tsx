import { useTranslation } from '@/i18n';
import type { NativeAgent, NativeBudget, NativeTeamTemplate } from '@/shared';
import { BudgetLine, budgetWords } from '../BudgetLine';
import { groupBySource } from '../sourceGroups';
import { AgentCard, sourceOf } from './AgentCard';
import { teamsNaming } from './agentRules';
import { PlusIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useLedgerView } from '@/hooks/useLedgerView';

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
  const ledger = useLedgerView();
  const actions = (
    <div className="flex flex-wrap items-center gap-2">
      <Button variant="primary" disabled={busy} onClick={onCreate}>{t('agents.new')}</Button>
      <Button variant="line" disabled={busy} onClick={onImport}>{t('agents.import')}</Button>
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
  const card = (agent: NativeAgent) => (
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
  );
  if (ledger) {
    return (
      <>
        <div className="ledger-intro">
          <span className="ledger-intro__mg">{t('agents.count', { count: agents.length })}</span>
          <p>{t('agents.intro')}</p>
          <span className="flex items-center gap-2">
            <Button variant="line" size="sm" disabled={busy} onClick={onImport}>{t('agents.import')}</Button>
            <Button variant="primary" disabled={busy} onClick={onCreate}>
              <PlusIcon aria-hidden="true" className="h-3.5 w-3.5" />
              {t('agents.new')}
            </Button>
          </span>
        </div>
        {budget && (
          <div className="ledger-lrow">
            <span aria-hidden="true" />
            <BudgetLine budget={budget} label={t('agents.budget', budgetWords(budget))} over={agents.some(agent => agent.overBudget)} />
          </div>
        )}
        {groupBySource(agents, sourceOf, agent => agent.plugin).map(group => (
          <section key={group.key} data-agent-group={group.key} aria-labelledby={`agent-group-${group.key}`}>
            <div className="ledger-lh">
              <span className="ledger-lh__mg">{group.items.length}</span>
              <h2 id={`agent-group-${group.key}`}>
                {group.plugin === undefined ? t(`agents.source.${group.source}`) : t('agents.source.plugin', { plugin: group.plugin })}
              </h2>
              <span className="ledger-lh__aside">{group.source === 'app' ? t('agents.appAside') : ''}</span>
            </div>
            <ul className="agent-rows">{group.items.map(card)}</ul>
          </section>
        ))}
      </>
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
        {agents.map(card)}
      </ul>
    </>
  );
}
