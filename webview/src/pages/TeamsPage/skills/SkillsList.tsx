import { useTranslation } from '@/i18n';
import type { NativeBudget, NativeSkill } from '@/shared';
import { BudgetLine, budgetWords } from '../BudgetLine';
import { primaryButton, quietButton } from '../styles';
import { SkillCard, skillSource } from './SkillCard';

interface Props {
  skills: NativeSkill[];
  budget?: NativeBudget;
  toggling: string | null;
  busy: boolean;
  onCreate: () => void;
  onImport: () => void;
  onToggle: (skill: NativeSkill, enabled: boolean) => void;
  onEdit: (skill: NativeSkill) => void;
  onDuplicate: (skill: NativeSkill) => void;
  onDelete: (skill: NativeSkill) => void;
}

/** The intro, New skill and Import, the budget line and a card per skill. */
export function SkillsList({ skills, budget, toggling, busy, onCreate, onImport, onToggle, onEdit, onDuplicate, onDelete }: Props) {
  const { t } = useTranslation('teams');
  const actions = (
    <div className="flex flex-wrap items-center gap-2">
      <button type="button" disabled={busy} onClick={onCreate} className={primaryButton}>{t('skills.new')}</button>
      <button type="button" disabled={busy} onClick={onImport} className={quietButton}>{t('skills.import')}</button>
    </div>
  );
  if (skills.length === 0) {
    return (
      <section data-skills-empty className="space-y-3 rounded-[10px] border border-dashed border-border-default p-4">
        <h2 className="m-0 text-title font-semibold text-text-primary">{t('skills.empty.title')}</h2>
        <p className="m-0 text-sm text-text-secondary">{t('skills.intro')}</p>
        <p className="m-0 text-xs text-text-secondary">{t('skills.empty.hint')}</p>
        {actions}
      </section>
    );
  }
  return (
    <>
      <div className="flex flex-wrap items-start gap-3">
        <p className="m-0 min-w-0 flex-1 basis-64 text-sm text-text-secondary">{t('skills.intro')}</p>
        {actions}
      </div>
      {budget && <BudgetLine budget={budget} label={t('skills.budget', budgetWords(budget))} over={skills.some(skill => skill.overBudget)} />}
      <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(min(100%,22rem),1fr))] gap-3 p-0">
        {skills.map(skill => (
          <SkillCard
            key={skill.name}
            skill={skill}
            toggling={toggling === skill.name}
            busy={busy}
            onToggle={(enabled) => onToggle(skill, enabled)}
            onEdit={() => onEdit(skill)}
            onDuplicate={() => onDuplicate(skill)}
            onDelete={skillSource(skill) === 'user' ? () => onDelete(skill) : undefined}
          />
        ))}
      </ul>
    </>
  );
}
