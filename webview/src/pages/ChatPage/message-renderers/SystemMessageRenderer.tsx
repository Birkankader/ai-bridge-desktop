import React from 'react';
import { LoadedMessageDto, getTextContent } from '../../../types';
import { useTranslation } from '@/i18n';
import { NativePlanNotice } from './NativePlanNotice';
import { NativeHookNotice } from './NativeHookNotice';
import { NativeGoalNotice } from './NativeGoalNotice';
import { ProjectRulesNotice } from './ProjectRulesNotice';
import { MemorySavedNotice } from './MemorySavedNotice';
import { MemoryRecallNotice } from './MemoryRecallNotice';

interface SystemMessageRendererProps {
  message: LoadedMessageDto;
}

export const SystemMessageRenderer: React.FC<SystemMessageRendererProps> = ({ message }) => {
  const { t } = useTranslation('chat');
  if (message.runtimeId === 'native' && message.nativePlan) {
    return <NativePlanNotice plan={message.nativePlan} />;
  }
  if (message.runtimeId === 'native' && message.nativeGoal) {
    return <NativeGoalNotice goal={message.nativeGoal} />;
  }
  if (message.runtimeId === 'native' && message.nativeHook) {
    return <NativeHookNotice hook={message.nativeHook} />;
  }
  if (message.runtimeId === 'native' && message.nativeRulesNotice) {
    return <ProjectRulesNotice files={message.nativeRulesNotice} />;
  }
  if (message.runtimeId === 'native' && message.nativeMemorySaved) {
    return <MemorySavedNotice event={message.nativeMemorySaved} />;
  }
  if (message.runtimeId === 'native' && message.nativeMemoryRecall) {
    return <MemoryRecallNotice event={message.nativeMemoryRecall} />;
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
  const native = message.runtimeId === 'native';
  // The journal row holds the original envelopes and has no text of its own.
  if (message.uuid?.startsWith('native-journal:')) return null;
  const text = getTextContent(message);
  if (!text) return null;
  // Native retry, truncation, budget and rule notices are user-facing status,
  // not developer detail: they must be readable and announced to assistive tech.
  if (native) {
    return (
      <div className="justify-center py-3" role="status" aria-live="polite">
        <div className="px-4 py-2 bg-surface-hover border border-border-default/50 rounded-lg text-2xs text-text-secondary font-mono whitespace-pre-wrap break-words">
          {text}
        </div>
      </div>
    );
  }
  return (
    <div className="justify-center py-3 hidden">
      <div className="px-4 py-2 bg-surface-hover border border-border-default/50 rounded-lg text-2xs text-text-secondary font-mono">
        {text}
      </div>
    </div>
  );
};
