import { useTranslation } from '@/i18n';
import type { NativeBudget, NativeSkill } from '@/shared';
import { BudgetLine, budgetWords } from '../BudgetLine';
import { SkillCard, skillSource } from './SkillCard';
import { PlusIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useLedgerView } from '@/hooks/useLedgerView';
import { groupBySource } from '../sourceGroups';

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
  const ledger = useLedgerView();
  const actions = (
    <div className="flex flex-wrap items-center gap-2">
      <Button variant="primary" disabled={busy} onClick={onCreate}>{t('skills.new')}</Button>
      <Button variant="line" disabled={busy} onClick={onImport}>{t('skills.import')}</Button>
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
  const card = (skill: NativeSkill) => (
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
  );
  if (ledger) {
    return (
      <>
        <div className="ledger-intro">
          <span className="ledger-intro__mg">{t('skills.count', { count: skills.length })}</span>
          <p>{t('skills.intro')}</p>
          <span className="flex items-center gap-2">
            <Button variant="line" size="sm" disabled={busy} onClick={onImport}>{t('skills.import')}</Button>
            <Button variant="primary" disabled={busy} onClick={onCreate}>
              <PlusIcon aria-hidden="true" className="h-3.5 w-3.5" />
              {t('skills.new')}
            </Button>
          </span>
        </div>
        {budget && (
          <div className="ledger-lrow">
            <span aria-hidden="true" />
            <BudgetLine budget={budget} label={t('skills.budget', budgetWords(budget))} over={skills.some(skill => skill.overBudget)} />
          </div>
        )}
        {groupBySource(skills, skillSource, skill => skill.plugin).map(group => (
          <section key={group.key} data-skill-group={group.key} aria-labelledby={`skill-group-${group.key}`}>
            <div className="ledger-lh">
              <span className="ledger-lh__mg">{group.items.length}</span>
              <h2 id={`skill-group-${group.key}`}>
                {group.plugin === undefined ? t(`skills.source.${group.source}`) : t('skills.source.plugin', { plugin: group.plugin })}
              </h2>
              <span className="ledger-lh__aside" />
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
        <p className="m-0 min-w-0 flex-1 basis-64 text-sm text-text-secondary">{t('skills.intro')}</p>
        {actions}
      </div>
      {budget && <BudgetLine budget={budget} label={t('skills.budget', budgetWords(budget))} over={skills.some(skill => skill.overBudget)} />}
      <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(min(100%,22rem),1fr))] gap-3 p-0">
        {skills.map(card)}
      </ul>
    </>
  );
}
