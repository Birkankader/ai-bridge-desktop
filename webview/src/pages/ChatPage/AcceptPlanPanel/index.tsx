import { useCallback, useMemo } from 'react';
import { ClipboardDocumentListIcon } from '@heroicons/react/24/outline';
import { OptionItem } from '../ApprovalPanel/OptionButton';
import { ApprovalPanel } from '../ApprovalPanel';
import { useChatStreamContext } from '../../../contexts/ChatStreamContext';
import { useSessionContext } from '../../../contexts/SessionContext';
import { InputModeValues } from '../../../types/chatInput';
import type { PendingPlanApproval } from '../../../hooks/usePendingPlanApproval';
import { useTranslation } from '@/i18n';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';

interface Props {
  pending: PendingPlanApproval;
  onApprove: (controlRequestId: string) => Promise<boolean> | void;
  onDeny: (controlRequestId: string, reason?: string) => Promise<boolean> | void;
}

export function AcceptPlanPanel(props: Props) {
  const { pending, onApprove, onDeny } = props;
  const { stop } = useChatStreamContext();
  const { setInputMode } = useSessionContext();
  const { t } = useTranslation('chat');
  // The plan belongs to whichever agent is running this chat.
  const agent = agentName(useChatHarness());

  const options: OptionItem[] = useMemo(() => [
    { key: '1', label: t('acceptPlan.options.autoAccept') },
    { key: '2', label: t('acceptPlan.options.manualApprove') },
    { key: '3', label: t('acceptPlan.options.keepPlanning') },
  ], [t]);

  const handleOptionSelect = useCallback(async (index: number) => {
    if (index === 0) {
      if (await onApprove(pending.controlRequestId) !== false) setInputMode(InputModeValues.AUTO_EDIT);
    } else if (index === 1) {
      if (await onApprove(pending.controlRequestId) !== false) setInputMode(InputModeValues.ASK_BEFORE_EDIT);
    } else if (index === 2) {
      onDeny(pending.controlRequestId);
      stop();
    }
  }, [pending, onApprove, onDeny, setInputMode, stop]);

  const handleTextSubmit = useCallback((text: string) => {
    return onDeny(pending.controlRequestId, text);
  }, [pending, onDeny]);

  const handleCancel = useCallback(() => {
    onDeny(pending.controlRequestId);
    stop();
  }, [pending, onDeny, stop]);

  return (
    <ApprovalPanel
      busy={pending.status === 'sending'}
      error={pending.error}
      title={t('acceptPlan.title')}
      icon={<ClipboardDocumentListIcon />}
      subtitle={t('acceptPlan.subtitle')}
      options={options}
      onOptionSelect={handleOptionSelect}
      textareaPlaceholder={t('acceptPlan.textareaPlaceholder', { agent })}
      onTextSubmit={handleTextSubmit}
      onCancel={handleCancel}
    />
  );
}
