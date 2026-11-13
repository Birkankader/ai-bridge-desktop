import type { TeamStartBlock } from '@/hooks/useStartTeamChat';
import { useTranslation } from '@/i18n';
import type { NativeAgent, NativeTeamTemplate } from '@/shared';
import { TeamCard } from './TeamCard';
import { primaryButton } from './styles';

interface Props {
  templates: NativeTeamTemplate[];
  enabled: string[];
  /** Every agent the core lists, for the look of each chip. */
  agents?: NativeAgent[];
  busy: boolean;
  onCreate: () => void;
  onEdit: (template: NativeTeamTemplate) => void;
  onDuplicate: (template: NativeTeamTemplate) => void;
  onDelete: (template: NativeTeamTemplate) => void;
  onStart?: (template: NativeTeamTemplate) => void;
  startBlock?: TeamStartBlock;
}

/** The intro, New team, and the cards (or what a team is, when there are none). */
export function TeamsList({ templates, enabled, agents, busy, onCreate, onEdit, onDuplicate, onDelete, onStart, startBlock }: Props) {
  const { t } = useTranslation('teams');
  const create = (
    <button type="button" disabled={busy} onClick={onCreate} className={primaryButton}>{t('new')}</button>
  );
  if (templates.length === 0) {
    return (
      <section data-teams-empty className="space-y-3 rounded-[10px] border border-dashed border-border-default p-4">
        <h2 className="m-0 text-title font-semibold text-text-primary">{t('empty.title')}</h2>
        <p className="m-0 text-sm text-text-secondary">{t('intro')}</p>
        <div>{create}</div>
        <p className="m-0 text-xs text-text-secondary">{t('empty.hint')}</p>
      </section>
    );
  }
  return (
    <>
      <div className="flex flex-wrap items-start gap-3">
        <p className="m-0 min-w-0 flex-1 basis-64 text-sm text-text-secondary">{t('intro')}</p>
        {create}
      </div>
      <ul className="m-0 mt-4 grid list-none grid-cols-[repeat(auto-fill,minmax(min(100%,22rem),1fr))] gap-3 p-0">
        {templates.map(template => (
          <TeamCard
            key={`${template.id}:${template.updatedAt ?? ''}`}
            template={template}
            enabled={enabled}
            agents={agents}
            busy={busy}
            onEdit={() => onEdit(template)}
            onDuplicate={() => onDuplicate(template)}
            onDelete={() => onDelete(template)}
            onStart={onStart}
            startBlock={startBlock}
          />
        ))}
      </ul>
    </>
  );
}
