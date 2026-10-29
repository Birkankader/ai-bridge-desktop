import React from 'react';
import { LoadedMessageDto, getTextContent } from '../../../types';
import { useTranslation } from '@/i18n';
import { NativePlanNotice } from './NativePlanNotice';

interface SystemMessageRendererProps {
  message: LoadedMessageDto;
}

export const SystemMessageRenderer: React.FC<SystemMessageRendererProps> = ({ message }) => {
  const { t } = useTranslation('chat');
  if (message.runtimeId === 'native' && message.nativePlan) {
    return <NativePlanNotice plan={message.nativePlan} />;
  }
  if (message.runtimeId === 'native' && message.nativeCompaction) {
    const event = message.nativeCompaction;
    return <div role="status" className="my-3 space-y-2 rounded-lg border border-border-default/50 bg-surface-hover px-4 py-3 text-sm text-text-secondary">
      <p className="font-medium">{t(event.trigger === 'threshold' ? 'compaction.noticeThreshold' : event.trigger === 'automatic' ? 'compaction.noticeAutomatic' : 'compaction.notice')}</p>
      <p className="text-xs">{t('compaction.byteChange', { before: event.beforeContextJsonBytes.toLocaleString(), after: event.afterContextJsonBytes.toLocaleString() })}</p>
      <p className="text-xs">{t('compaction.historyKept')}</p>
      <details><summary className="cursor-pointer">{t('compaction.summary')}</summary><p className="mt-2 whitespace-pre-wrap break-words">{event.summary}</p></details>
    </div>;
  }
  return (
    <div className={`justify-center py-3 ${message.runtimeId === 'native' && message.uuid?.startsWith('native-restore:') ? '' : 'hidden'}`} role={message.runtimeId === 'native' && message.uuid?.startsWith('native-restore:') ? 'status' : undefined}>
      <div className="px-4 py-2 bg-surface-hover border border-border-default/50 rounded-lg text-[0.7692rem] text-text-secondary font-mono">
        {getTextContent(message)}
      </div>
    </div>
  );
};
