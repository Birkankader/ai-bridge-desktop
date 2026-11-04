import { useEffect, useState } from 'react';
import { UserGroupIcon } from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type NativeTeamTemplate, type NativeTeamTemplateList } from '@/shared';
import { useTranslation } from '@/i18n';

interface Props {
  onPick: (template: NativeTeamTemplate) => void;
}

/**
 * The team templates in the attach menu of a built-in chat, read each time the menu opens. Picking
 * one attaches it to this message; it grants nothing.
 */
export function AttachTeamList({ onPick }: Props) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const [list, setList] = useState<NativeTeamTemplateList | null>(null);
  const [error, setError] = useState('');

  useEffect(() => {
    let current = true;
    void (async () => {
      try {
        const answer = await send(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}) as NativeTeamTemplateList;
        if (current) setList(answer);
      } catch (caught) {
        if (current) setError(caught instanceof Error ? caught.message : String(caught));
      }
    })();
    return () => { current = false; };
  }, [send]);

  const templates = list?.templates ?? [];
  return (
    <div data-attach-teams className="mt-1 border-t border-border-default pt-1">
      <p className="m-0 px-3 py-1 text-[0.8462rem] font-medium text-text-tertiary">{t('native.team.heading')}</p>
      {(list?.notice || error) && (
        <p role="status" className="m-0 px-3 py-1 text-[0.8462rem] leading-snug text-state-warning-fg">{list?.notice || error}</p>
      )}
      {list && templates.length === 0 && !list.notice && (
        <p className="m-0 px-3 py-1 text-[0.8462rem] leading-snug text-text-tertiary">{t('native.team.empty')}</p>
      )}
      {templates.map(template => (
        <button
          key={template.id}
          type="button"
          onClick={() => onPick(template)}
          title={template.description || undefined}
          className="w-full px-3 py-1.5 text-start text-xs text-text-secondary hover:bg-surface-hover flex items-center gap-2"
        >
          <UserGroupIcon className="h-3 w-3 shrink-0" aria-hidden="true" />
          <span className="truncate">{template.name}</span>
        </button>
      ))}
    </div>
  );
}
