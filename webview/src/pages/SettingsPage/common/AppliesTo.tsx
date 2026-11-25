import { useTranslation } from '@/i18n';

/** Whose chats use a setting: the built-in agent's only, or every agent's. */
export type AppliesToAgents = 'builtIn' | 'every';

interface AppliesToProps {
  agents: AppliesToAgents;
  /** The reason in the tooltip, where this box's answer is more than the two words say. */
  hint?: string;
}

/**
 * Which agents a box or row of a page above the agent switch reaches (Commands & skills, Plugins &
 * hooks), where the page itself cannot say it: the words on a chip, the reason in its tooltip.
 * A screen reader hears "Applies to:" before the words.
 */
export function AppliesTo({ agents, hint }: AppliesToProps) {
  const { t } = useTranslation('settings');
  return (
    <span
      data-applies-to={agents}
      tabIndex={0}
      title={hint ?? t(`appliesTo.${agents}Hint`)}
      className={`inline-flex h-5 shrink-0 items-center whitespace-nowrap rounded-full border px-2 text-caption font-medium leading-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus ${
        agents === 'every'
          ? 'border-border-default text-text-secondary'
          : 'border-accent-primary/40 bg-accent-primary/10 text-text-primary'
      }`}
    >
      <span className="sr-only">{t('appliesTo.label')} </span>
      {t(`appliesTo.${agents}`)}
    </span>
  );
}
