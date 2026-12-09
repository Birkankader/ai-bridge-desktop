import { useRef, useState } from 'react';
import { EllipsisVerticalIcon } from '@heroicons/react/24/outline';
import { RailMenu, type RailMenuItem } from '@/components/AppShell/RailMenu';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import type { NativeItemSource, NativeSkill } from '@/shared';
import { Button } from '@/components/Button';
import { useLedgerView } from '@/hooks/useLedgerView';

type Translate = (key: string, options?: Record<string, unknown>) => string;

/** Where a listed skill comes from; a list of an older core says only `bundled`. */
export function skillSource(skill: Pick<NativeSkill, 'source' | 'bundled'>): NativeItemSource {
  return skill.source ?? (skill.bundled ? 'app' : 'user');
}

/** How a skill is started (only by `/name`, only by the agent) and what it brings, one short phrase each. */
export function skillNotes(skill: NativeSkill, t: Translate): string[] {
  const notes: string[] = [];
  if (skill.modelInvocable === false) notes.push(t('skills.onlyByCommand', { name: skill.name }));
  if (skill.userInvocable === false) notes.push(t('skills.agentOnly'));
  if (skill.argumentHint) notes.push(t('skills.argumentHint', { hint: skill.argumentHint }));
  if (skill.allowedTools?.length) notes.push(t('skills.allowedTools', { tools: skill.allowedTools.join(', ') }));
  if (skill.files) notes.push(t('skills.files', { count: skill.files }));
  return notes;
}

interface Props {
  skill: NativeSkill;
  toggling: boolean;
  busy: boolean;
  onToggle: (enabled: boolean) => void;
  onEdit: () => void;
  onDuplicate: () => void;
  /** Absent for a skill that is not the user's own. */
  onDelete?: () => void;
}

/** One skill on the list: its `/` name, where it comes from, how it starts, its switch, and what can be done with it. */
export function SkillCard({ skill, toggling, busy, onToggle, onEdit, onDuplicate, onDelete }: Props) {
  const { t } = useTranslation('teams');
  const ledger = useLedgerView();
  const trigger = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const source = skillSource(skill);
  const notes = skill.problem ? [] : skillNotes(skill, t);
  const shownName = skill.userInvocable === false ? skill.name : `/${skill.name}`;
  const toggle = () => {
    if (menu) { setMenu(null); return; }
    const box = trigger.current?.getBoundingClientRect();
    setMenu({ x: box?.right ?? 0, y: box?.bottom ?? 0 });
  };
  const items: RailMenuItem[] = [
    { id: 'duplicate', label: t('skills.card.duplicate'), onSelect: () => { setMenu(null); onDuplicate(); } },
    ...(onDelete ? [{ id: 'delete', label: t('skills.card.delete'), danger: true, onSelect: () => { setMenu(null); onDelete(); } }] : []),
  ];
  const moreButton = (
    <button
      ref={trigger}
      type="button"
      disabled={busy}
      onClick={toggle}
      aria-haspopup="menu"
      aria-expanded={menu !== null}
      aria-label={t('skills.card.more', { name: skill.name })}
      className={ledger ? 'agent-row__more' : 'grid h-8 w-8 shrink-0 place-items-center rounded-md text-text-secondary hover:bg-surface-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus [&>svg]:h-5 [&>svg]:w-5'}
    >
      <EllipsisVerticalIcon aria-hidden="true" />
    </button>
  );
  const switchButton = (
    <ToggleSwitch
      checked={skill.enabled}
      disabled={Boolean(skill.problem) || toggling}
      ariaLabel={t('skills.card.switch', { name: skill.name })}
      onChange={onToggle}
    />
  );
  const openLabel = skill.problem && source === 'user' ? t('skills.card.fix') : source === 'user' ? t('skills.card.edit') : t('skills.card.open');
  const menuLayer = menu && (
    <RailMenu
      x={menu.x}
      y={menu.y}
      align="end"
      label={t('skills.card.more', { name: skill.name })}
      trigger={trigger}
      onClose={() => setMenu(null)}
      items={items}
    />
  );
  if (ledger) {
    // The same line of the record as an agent's: the `/` mark in the margin, the name that opens it,
    // what it is for and how it starts, its file as a tag, its switch.
    return (
      <li data-skill={skill.name} data-off={skill.enabled ? undefined : ''} className="agent-row">
        <span className="agent-row__mg">
          <span aria-hidden="true" className="ledger-skill-mark">/</span>
        </span>
        <span className="agent-row__body">
          <h3 className="agent-row__name">
            <button type="button" disabled={busy} onClick={onEdit}>
              <span dir="ltr">{shownName}</span>
            </button>
          </h3>
          {skill.problem && (
            <span data-skill-problem title={t(`skills.problem.${skill.problem}`)} className="agent-row__desc agent-row__desc--warn">{t(`skills.problem.${skill.problem}`)}</span>
          )}
          {(!skill.problem || skill.problem === 'invocation') && skill.description && (
            <span title={skill.description} className="agent-row__desc">{skill.description}</span>
          )}
          {notes.length > 0 && <span dir="auto" title={notes.join(' · ')} className="agent-row__note">{notes.join(' · ')}</span>}
          {skill.overBudget && <span className="agent-row__desc agent-row__desc--warn">{t('skills.card.overBudget')}</span>}
        </span>
        <span className="agent-row__chips">
          <span className="ledger-tag">SKILL.md</span>
          {skill.files ? <span className="ledger-tag">{t('skills.files', { count: skill.files })}</span> : null}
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
    <li data-skill={skill.name} className="space-y-2 rounded-[10px] border border-border-default bg-surface-raised p-3">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <h2 title={shownName} className="m-0 truncate text-start text-title font-semibold text-text-primary">
            <span dir="ltr" className="font-mono">{shownName}</span>
          </h2>
          <p className="m-0 mt-0.5 text-xs text-text-tertiary">
            {source === 'plugin' ? t('skills.source.plugin', { plugin: skill.plugin ?? '' }) : t(`skills.source.${source}`)}
          </p>
        </div>
        {switchButton}
        {moreButton}
      </div>
      {/* Two lines at most, as on the agents list; the whole text is on hover. */}
      {skill.problem
        ? <p title={t(`skills.problem.${skill.problem}`)} data-skill-problem className="m-0 line-clamp-2 break-words text-sm text-state-warning-fg">{t(`skills.problem.${skill.problem}`)}</p>
        : null}
      {/* An invocation problem keeps the description, so the user sees which skill it is. */}
      {(!skill.problem || skill.problem === 'invocation') && skill.description && (
        <p title={skill.description} className="m-0 line-clamp-2 break-words text-sm text-text-secondary">{skill.description}</p>
      )}
      {notes.length > 0 && (
        <div className="flex flex-wrap gap-x-3 gap-y-0.5">
          {notes.map(note => (
            <p key={note} dir="auto" title={note} className="m-0 line-clamp-2 min-w-0 break-words text-xs text-text-tertiary">{note}</p>
          ))}
        </div>
      )}
      {skill.overBudget && <p className="m-0 text-xs text-state-warning-fg">{t('skills.card.overBudget')}</p>}
      <div className="flex flex-wrap items-center gap-2 pt-1">
        <Button variant="line" disabled={busy} onClick={onEdit}>
          {openLabel}
        </Button>
      </div>
      {menuLayer}
    </li>
  );
}
