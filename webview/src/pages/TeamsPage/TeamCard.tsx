import { useId, useRef, useState } from 'react';
import { EllipsisVerticalIcon } from '@heroicons/react/24/outline';
import { RailMenu } from '@/components/AppShell/RailMenu';
import { AgentMark, TeamMark } from '@/components/Identity';
import { useLedgerView } from '@/hooks/useLedgerView';
import type { TeamStartBlock } from '@/hooks/useStartTeamChat';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import type { NativeAgent, NativeTeamTemplate } from '@/shared';
import { Button } from '@/components/Button';
import { TeamGraph } from './TeamGraph';

interface Props {
  template: NativeTeamTemplate;
  /** The agents that are on now; one the team names that is not here is struck through. */
  enabled: string[];
  /** Every agent the core lists, for each chip's look; absent reads the window's list. */
  agents?: NativeAgent[];
  busy: boolean;
  onEdit: () => void;
  onDuplicate: () => void;
  onDelete: () => void;
  /** Absent hides the button. */
  onStart?: (template: NativeTeamTemplate) => void;
  /** Why Start a chat is off, shown beside it; null when it can start. */
  startBlock?: TeamStartBlock;
}

/** One team on the list: what it is made of at a glance, and what can be done with it. */
export function TeamCard({ template, enabled, agents, busy, onEdit, onDuplicate, onDelete, onStart, startBlock = null }: Props) {
  const { t } = useTranslation('teams');
  const ledger = useLedgerView();
  const trigger = useRef<HTMLButtonElement>(null);
  const reasonId = useId();
  const reason = startBlock === 'noProject' ? t('card.startNoProject') : startBlock === 'notBuiltIn' ? t('card.startNotBuiltIn') : undefined;
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const steps = template.plan?.steps.length ?? 0;
  const toggle = () => {
    if (menu) { setMenu(null); return; }
    const box = trigger.current?.getBoundingClientRect();
    setMenu({ x: box?.right ?? 0, y: box?.bottom ?? 0 });
  };
  const moreMenu = menu && (
    <RailMenu
      x={menu.x}
      y={menu.y}
      align="end"
      label={t('card.more', { name: template.name })}
      trigger={trigger}
      onClose={() => setMenu(null)}
      items={[
        { id: 'duplicate', label: t('card.duplicate'), onSelect: () => { setMenu(null); onDuplicate(); } },
        { id: 'delete', label: t('card.delete'), danger: true, onSelect: () => { setMenu(null); onDelete(); } },
      ]}
    />
  );
  const startReason = onStart && startBlock && (
    <p id={reasonId} data-start-reason className="m-0 text-xs text-text-secondary">
      {reason}
      {startBlock === 'notBuiltIn' && (
        <>
          {' '}
          <button
            type="button"
            onClick={() => { void openSettingsAt(Route.SETTINGS_MODEL); }}
            className="text-text-link underline hover:no-underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          >
            {t('card.openModelSettings')}
          </button>
        </>
      )}
    </p>
  );
  if (ledger) {
    // The Ledger view: a row of the record, as the mockup sets it. The mark in the margin, the name
    // large, its agents in the record's face, what it does in figures, its steps drawn at the end.
    return (
      <li data-team={template.id} className="team-row">
        <span className="team-row__mg"><TeamMark id={template.id} color={template.color ?? null} icon={template.icon ?? null} size="lg" /></span>
        <div className="min-w-0">
          <h2 className="team-row__name" title={template.name}>
            <button type="button" disabled={busy} onClick={onEdit}>{template.name}</button>
          </h2>
          {template.description && <p className="team-row__desc">{template.description}</p>}
          <ul className="team-row__agents" aria-label={t('card.agents')}>
            {template.agents.length === 0
              ? <li>{t('card.generalOnly')}</li>
              : template.agents.map(agent => {
                const off = !enabled.includes(agent);
                const known = agents?.find(candidate => candidate.name === agent);
                return (
                  <li key={agent} title={agent} data-off={off ? '' : undefined}>
                    {agents
                      ? <AgentMark name={agent} color={known?.color ?? null} icon={known?.icon ?? null} />
                      : <AgentMark name={agent} />}
                    <span dir="ltr">{agent}</span>
                    {off && <span className="team-row__off">{t('card.agentOff')}</span>}
                  </li>
                );
              })}
          </ul>
          <p className="team-row__meta">
            <span>{steps > 0 ? t('card.steps', { count: steps }) : t('card.noSteps')}</span>
            {template.maxParallel !== undefined && <span>{t('card.parallel', { count: template.maxParallel })}</span>}
          </p>
          <div className="team-row__acts">
            {onStart && (
              <Button variant="primary" size="sm"
                disabled={busy || startBlock !== null}
                title={reason}
                aria-describedby={startBlock ? reasonId : undefined}
                onClick={() => onStart(template)}
              >
                {t('card.start')}
              </Button>
            )}
            <Button variant="line" size="sm" disabled={busy} onClick={onEdit}>{t('card.edit')}</Button>
            <button
              ref={trigger}
              type="button"
              disabled={busy}
              onClick={toggle}
              aria-haspopup="menu"
              aria-expanded={menu !== null}
              aria-label={t('card.more', { name: template.name })}
              className="team-row__more"
            >
              <EllipsisVerticalIcon aria-hidden="true" />
            </button>
          </div>
          {startReason}
        </div>
        <TeamGraph name={template.name} steps={template.plan?.steps ?? []} />
        {moreMenu}
      </li>
    );
  }
  return (
    <li data-team={template.id} className="space-y-2 rounded-[10px] border border-border-default bg-surface-raised p-3">
      <div className="flex items-start gap-2">
        <TeamMark id={template.id} color={template.color ?? null} icon={template.icon ?? null} size="md" className="mt-0.5" />
        <div className="min-w-0 flex-1">
          <h2 title={template.name} className="m-0 truncate text-title font-semibold text-text-primary">{template.name}</h2>
          {template.description && (
            <p title={template.description} className="m-0 mt-0.5 line-clamp-2 text-sm text-text-secondary">{template.description}</p>
          )}
        </div>
        <button
          ref={trigger}
          type="button"
          disabled={busy}
          onClick={toggle}
          aria-haspopup="menu"
          aria-expanded={menu !== null}
          aria-label={t('card.more', { name: template.name })}
          className="grid h-8 w-8 shrink-0 place-items-center rounded-md text-text-secondary hover:bg-surface-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus [&>svg]:h-5 [&>svg]:w-5"
        >
          <EllipsisVerticalIcon aria-hidden="true" />
        </button>
      </div>
      <ul className="m-0 flex list-none flex-wrap gap-1.5 p-0" aria-label={t('card.agents')}>
        {template.agents.length === 0
          ? <li className="text-xs text-text-secondary">{t('card.generalOnly')}</li>
          : template.agents.map(agent => {
            const off = !enabled.includes(agent);
            const known = agents?.find(candidate => candidate.name === agent);
            return (
              <li
                key={agent}
                title={agent}
                className={`flex max-w-full items-center gap-1 overflow-hidden rounded-full bg-surface-hover py-0.5 pe-2 ps-0.5 text-xs ${off ? 'text-text-tertiary' : 'text-text-primary'}`}
              >
                {agents
                  ? <AgentMark name={agent} color={known?.color ?? null} icon={known?.icon ?? null} className={off ? 'opacity-60' : ''} />
                  : <AgentMark name={agent} className={off ? 'opacity-60' : ''} />}
                <span dir="ltr" className={`min-w-0 truncate ${off ? 'line-through' : ''}`}>{agent}</span>
                {off && <span className="shrink-0 text-state-warning-fg">{t('card.agentOff')}</span>}
              </li>
            );
          })}
      </ul>
      <p className="m-0 text-xs text-text-secondary">
        {steps > 0 ? t('card.steps', { count: steps }) : t('card.noSteps')}
        {template.maxParallel !== undefined && <> · {t('card.parallel', { count: template.maxParallel })}</>}
      </p>
      <div className="flex flex-wrap items-center gap-2 pt-1">
        {onStart && (
          <Button variant="primary"
            disabled={busy || startBlock !== null}
            title={reason}
            aria-describedby={startBlock ? reasonId : undefined}
            onClick={() => onStart(template)}
          >
            {t('card.start')}
          </Button>
        )}
        <Button variant="line" disabled={busy} onClick={onEdit}>{t('card.edit')}</Button>
      </div>
      {startReason}
      {moreMenu}
    </li>
  );
}
