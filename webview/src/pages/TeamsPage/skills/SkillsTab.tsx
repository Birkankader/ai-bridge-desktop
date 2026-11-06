import { useLocation, useNavigate } from 'react-router-dom';
import { useTranslation } from '@/i18n';
import { Route, parseSkillNameFromPath, routeToPath, skillToPath, withWorkingDir } from '@/router/routes';
import { BudgetLine, budgetWords } from '../BudgetLine';
import { SkillCard } from './SkillCard';
import { SkillView } from './SkillView';
import { useSkills } from './useSkills';

/**
 * The Skills tab: every skill the core lists with its on/off switch, and at `skills/<name>` one
 * skill. The skill editor goes where `SkillView` is (see there); New skill and Import skill folder
 * go beside the intro, as New agent and Import do on the Agents tab.
 */
export function SkillsTab() {
  const { t } = useTranslation('teams');
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const name = parseSkillNameFromPath(pathname);
  const skills = useSkills();
  const { list, error, isConnected } = skills;

  const toList = () => navigate(withWorkingDir(routeToPath(Route.SKILLS)));

  let body;
  if (!isConnected || !list) {
    body = error ? null : <p role="status" className="m-0 text-sm text-text-secondary">{t('skills.loading')}</p>;
  } else if (name !== null) {
    body = <SkillView key={name} name={name} skills={skills} onBack={toList} />;
  } else if (list.skills.length === 0) {
    body = (
      <section data-skills-empty className="space-y-3 rounded-[10px] border border-dashed border-border-default p-4">
        <h2 className="m-0 text-[1.0769rem] font-semibold text-text-primary">{t('skills.empty.title')}</h2>
        <p className="m-0 text-sm text-text-secondary">{t('skills.intro')}</p>
        <p className="m-0 text-xs text-text-secondary">{t('skills.empty.hint')}</p>
      </section>
    );
  } else {
    body = (
      <>
        <p className="m-0 text-sm text-text-secondary">{t('skills.intro')}</p>
        {list.budget && (
          <BudgetLine budget={list.budget} label={t('skills.budget', budgetWords(list.budget))} over={list.skills.some(skill => skill.overBudget)} />
        )}
        <ul className="m-0 grid list-none grid-cols-1 gap-3 p-0">
          {list.skills.map(skill => (
            <SkillCard
              key={skill.name}
              skill={skill}
              toggling={skills.toggling === skill.name}
              onToggle={(enabled) => { void skills.setEnabled(skill.name, enabled); }}
              onOpen={() => navigate(withWorkingDir(skillToPath(skill.name)))}
            />
          ))}
        </ul>
      </>
    );
  }

  return (
    <>
      {list?.notice && <p role="status" className="m-0 text-sm text-state-warning-fg">{list.notice}</p>}
      {error && <p role="status" data-skills-error className="m-0 text-sm text-state-error-fg">{error}</p>}
      {body}
    </>
  );
}
