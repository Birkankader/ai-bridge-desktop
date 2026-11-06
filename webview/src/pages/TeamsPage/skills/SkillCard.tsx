import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import type { NativeItemSource, NativeSkill } from '@/shared';
import { quietButton } from '../styles';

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
  onToggle: (enabled: boolean) => void;
  onOpen: () => void;
}

/** One skill on the list: its `/` name, where it comes from, how it starts, and its switch. */
export function SkillCard({ skill, toggling, onToggle, onOpen }: Props) {
  const { t } = useTranslation('teams');
  const source = skillSource(skill);
  const notes = skill.problem ? [] : skillNotes(skill, t);
  const shownName = skill.userInvocable === false ? skill.name : `/${skill.name}`;
  return (
    <li data-skill={skill.name} className="space-y-2 rounded-[10px] border border-border-default bg-surface-raised p-3">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <h2 title={shownName} className="m-0 truncate text-start text-[1.0769rem] font-semibold text-text-primary">
            <span dir="ltr" className="font-mono">{shownName}</span>
          </h2>
          <p className="m-0 mt-0.5 text-xs text-text-tertiary">
            {source === 'plugin' ? t('skills.source.plugin', { plugin: skill.plugin ?? '' }) : t(`skills.source.${source}`)}
          </p>
        </div>
        <ToggleSwitch
          checked={skill.enabled}
          disabled={Boolean(skill.problem) || toggling}
          ariaLabel={t('skills.card.switch', { name: skill.name })}
          onChange={onToggle}
        />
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
        <button type="button" onClick={onOpen} className={quietButton}>{t('skills.card.open')}</button>
      </div>
    </li>
  );
}
