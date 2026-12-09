import { useRef, useState } from 'react';
import { EllipsisVerticalIcon } from '@heroicons/react/24/outline';
import { RailMenu, type RailMenuItem } from '@/components/AppShell/RailMenu';
import { AgentMark } from '@/components/Identity';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import type { NativeAgent, NativeItemSource, NativeTeamRef } from '@/shared';
import { Button } from '@/components/Button';
import { useLedgerView } from '@/hooks/useLedgerView';

/** Where a listed agent comes from; a list of an older core says only `bundled`. */
export function sourceOf(agent: Pick<NativeAgent, 'source' | 'bundled'>): NativeItemSource {
  return agent.source ?? (agent.bundled ? 'app' : 'user');
}

interface Props {
  agent: NativeAgent;
  /** The team templates that name it. */
  teams: NativeTeamRef[];
  /** Its switch is being changed. */
  toggling: boolean;
  busy: boolean;
  onToggle: (enabled: boolean) => void;
  onEdit: () => void;
  onDuplicate: () => void;
  /** Absent for an agent that is not the user's own. */
  onDelete?: () => void;
}

/** One agent on the list: what it is at a glance, its switch, and what can be done with it. */
export function AgentCard({ agent, teams, toggling, busy, onToggle, onEdit, onDuplicate, onDelete }: Props) {
  const { t } = useTranslation('teams');
  const ledger = useLedgerView();
  const trigger = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const source = sourceOf(agent);
  const toggle = () => {
    if (menu) { setMenu(null); return; }
    const box = trigger.current?.getBoundingClientRect();
    setMenu({ x: box?.right ?? 0, y: box?.bottom ?? 0 });
  };
  const facts = [
    source === 'plugin' ? t('agents.source.plugin', { plugin: agent.plugin ?? '' }) : t(`agents.source.${source}`),
    ...(agent.readOnly ? [t('agents.card.readOnly')] : []),
    ...(agent.problem ? [] : [agent.tools === null ? t('agents.card.allTools') : t('agents.card.tools', { count: agent.tools.length })]),
    ...(agent.model ? [t('agents.card.model', { model: agent.model })] : []),
  ];
  const items: RailMenuItem[] = [
    { id: 'duplicate', label: t('agents.card.duplicate'), onSelect: () => { setMenu(null); onDuplicate(); } },
    ...(onDelete ? [{ id: 'delete', label: t('agents.card.delete'), danger: true, onSelect: () => { setMenu(null); onDelete(); } }] : []),
  ];
  const moreButton = (
    <button
      ref={trigger}
      type="button"
      disabled={busy}
      onClick={toggle}
      aria-haspopup="menu"
      aria-expanded={menu !== null}
      aria-label={t('agents.card.more', { name: agent.name })}
      className={ledger ? 'agent-row__more' : 'grid h-8 w-8 shrink-0 place-items-center rounded-md text-text-secondary hover:bg-surface-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus [&>svg]:h-5 [&>svg]:w-5'}
    >
      <EllipsisVerticalIcon aria-hidden="true" />
    </button>
  );
  const switchButton = (
    <ToggleSwitch
      checked={agent.enabled}
      disabled={Boolean(agent.problem) || toggling}
      ariaLabel={t('agents.card.switch', { name: agent.name })}
      onChange={onToggle}
    />
  );
  const openLabel = agent.problem && source === 'user' ? t('agents.card.fix') : source === 'user' ? t('agents.card.edit') : t('agents.card.open');
  const menuLayer = menu && (
    <RailMenu
      x={menu.x}
      y={menu.y}
      align="end"
      label={t('agents.card.more', { name: agent.name })}
      trigger={trigger}
      onClose={() => setMenu(null)}
      items={items}
    />
  );
  if (ledger) {
    // A line of the record: the mark in the margin, the file name that opens it, two lines of what
    // it is for, its facts as tags, its switch. The whole line opens it, under the switch and menu.
    const tags = [
      ...(agent.readOnly ? [t('agents.card.readOnly')] : []),
      ...(agent.problem ? [] : [agent.tools === null ? t('agents.card.allTools') : t('agents.card.tools', { count: agent.tools.length })]),
      ...(agent.model ? [agent.model] : []),
    ];
    return (
      <li data-agent={agent.name} data-off={agent.enabled ? undefined : ''} className="agent-row">
        <span className="agent-row__mg">
          <AgentMark name={agent.name} color={agent.color ?? null} icon={agent.icon ?? null} size="md" />
        </span>
        <span className="agent-row__body">
          <h3 className="agent-row__name">
            <button type="button" disabled={busy} onClick={onEdit}>
              <span dir="ltr">{agent.name}</span>
            </button>
          </h3>
          {agent.problem
            ? <span data-agent-problem className="agent-row__desc agent-row__desc--warn">{t(`agents.problem.${agent.problem}`)}</span>
            : <span title={agent.description} className="agent-row__desc">{agent.description}</span>}
          {agent.overBudget && <span className="agent-row__desc agent-row__desc--warn">{t('agents.card.overBudget')}</span>}
        </span>
        <span className="agent-row__chips">
          {tags.map(tag => <span key={tag} className="ledger-tag">{tag}</span>)}
          {teams.length > 0 && (
            <span className="ledger-tag ledger-tag--live" title={t('agents.card.usedBy', { count: teams.length, teams: teams.map(team => team.name).join(', ') })}>
              {teams[0].name}{teams.length > 1 ? ` +${teams.length - 1}` : ''}
            </span>
          )}
        </span>
        <span className="agent-row__ctl">
          {switchButton}
          {moreButton}
        </span>
        {menuLayer}
      </li>
    );
  }
  return (
    <li data-agent={agent.name} className="space-y-2 rounded-[10px] border border-border-default bg-surface-raised p-3">
      <div className="flex items-start gap-2">
        <AgentMark name={agent.name} color={agent.color ?? null} icon={agent.icon ?? null} size="md" className={`mt-0.5 ${agent.enabled ? '' : 'opacity-60'}`} />
        <div className="min-w-0 flex-1">
          <h2 title={agent.name} className="m-0 truncate text-start text-title font-semibold text-text-primary">
            <span dir="ltr">{agent.name}</span>
          </h2>
          <p className="m-0 mt-0.5 text-xs text-text-tertiary">{facts.join(' · ')}</p>
        </div>
        {switchButton}
        {moreButton}
      </div>
      {/* Two lines at most: a list of long descriptions reads as a wall. The whole text is on hover
          and stays in the page for a screen reader. */}
      {agent.problem
        ? <p data-agent-problem className="m-0 break-words text-sm text-state-warning-fg">{t(`agents.problem.${agent.problem}`)}</p>
        : <p title={agent.description} className="m-0 line-clamp-2 break-words text-sm text-text-secondary">{agent.description}</p>}
      {agent.overBudget && <p className="m-0 text-xs text-state-warning-fg">{t('agents.card.overBudget')}</p>}
      {teams.length > 0 && (
        <p className="m-0 break-words text-xs text-text-secondary">
          {t('agents.card.usedBy', { count: teams.length, teams: teams.map(team => team.name).join(', ') })}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2 pt-1">
        <Button variant="line" disabled={busy} onClick={onEdit}>
          {openLabel}
        </Button>
      </div>
      {menuLayer}
    </li>
  );
}
