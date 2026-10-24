import { useCallback, useEffect, useRef, KeyboardEvent } from 'react';
import toast from 'react-hot-toast';
import { i18n } from '@/i18n';
import { PendingAskUserQuestion } from '@/hooks/usePendingAskUserQuestion';
import { useApi } from '@/contexts/ApiContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { isMobile } from '@/config/environment';
import { useFormState } from './useFormState';
import { TabBar } from './TabBar';
import { OptionList } from './OptionList';
import { Footer } from './Footer';
import {
  CollapseToggle,
  CollapsedSummaryBar,
  useCollapsiblePanel,
} from '../PromptPanelChrome';

/**
 * The answer never reached the backend. The panel is dismissed up front (the flow is
 * unchanged), so the toast says Claude is still waiting and `onRestore` brings the
 * panel back: the toast promises a retry, and without it nothing could be retried.
 */
function reportResponseFailure(error: unknown, onRestore?: () => void): void {
  console.error('[AskUserQuestion] response failed', error);
  toast.error(i18n.t('aibridge:errors.permissionResponse'));
  onRestore?.();
}

interface Props {
  toolUse: PendingAskUserQuestion['toolUse'];
  controlRequestId?: string;
  onDismiss: () => void;
  /** Show the question again after its answer could not be sent. */
  onRestore?: () => void;
}

export const AskUserQuestionInputPanel = (props: Props) => {
  const { toolUse, controlRequestId, onDismiss, onRestore } = props;
  const api = useApi();
  const { stop } = useChatStreamContext();
  const panelRef = useRef<HTMLDivElement>(null);

  const questions = toolUse.input.questions;

  const form = useFormState(questions);
  const { collapsed, toggle: toggleCollapsed, expand } = useCollapsiblePanel();

  const questionText = form.currentQuestion.header
    ? form.currentQuestion.question
    : undefined;

  const handleCancel = useCallback(() => {
    if (controlRequestId) {
      api.tools.deny(toolUse.id, controlRequestId).catch((error) => reportResponseFailure(error, onRestore));
    }
    stop();
    onDismiss();
  }, [toolUse.id, controlRequestId, api, onDismiss, onRestore, stop]);

  // Esc: deny (capture phase)
  useEffect(() => {
    const handler = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        handleCancel();
      }
    };
    window.addEventListener('keydown', handler, true);
    return () => window.removeEventListener('keydown', handler, true);
  }, [handleCancel]);

  // Auto-focus panel on mount
  useEffect(() => {
    panelRef.current?.focus();
  }, []);

  const handleSubmit = () => {
    const result = form.submitCurrent();
    if (result !== null) {
      if (controlRequestId) {
        // A control_request was received: reply with a control_response
        api.tools.respond(toolUse.id, result, {
          controlRequestId,
          updatedInput: {
            questions: toolUse.input.questions,
            answers: form.buildAnswersRecord(),
          },
        }).catch((error) => reportResponseFailure(error, onRestore));
      } else {
        // No control_request received (fallback): the original tool_result approach
        api.tools.respond(toolUse.id, result).catch((error) => reportResponseFailure(error, onRestore));
      }
      onDismiss();
    }
  };

  const handleOtherKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Enter' && !e.shiftKey && !isMobile()) {
      e.preventDefault();
      handleSubmit();
    }
  };

  const summaryTitle = form.currentQuestion.header || form.currentQuestion.question;

  if (collapsed) {
    return (
      <div className="w-full max-w-[44rem] mx-auto px-4 pb-[14px] pt-2">
        <CollapsedSummaryBar title={summaryTitle} onExpand={expand} />
      </div>
    );
  }

  return (
    <div className="max-w-[44rem] mx-auto px-4 pb-[14px] pt-2">
      <div
        ref={panelRef}
        tabIndex={-1}
        className="relative rounded-lg border bg-surface-raised border-border-default outline-none"
      >
        {/* Tab bar */}
        <div className="px-3 pt-2">
          <div className="flex items-start gap-2">
            <div className="min-w-0 flex-1">
              <TabBar
                questions={questions}
                currentIndex={form.currentIndex}
                onTabClick={form.setCurrentIndex}
              />
            </div>
            <CollapseToggle collapsed={false} onToggle={toggleCollapsed} />
          </div>
          {questionText && (
            <div className="mt-4">
              <p className="text-text-primary text-[1rem]">{questionText}</p>
            </div>
          )}
        </div>

        {/* Options */}
        <OptionList
          options={form.allOptionsFor(form.currentIndex)}
          selected={form.currentField?.selected ?? []}
          multiSelect={form.currentQuestion.multiSelect}
          isOtherSelected={form.isOtherSelected(form.currentIndex)}
          otherText={form.currentField?.otherText ?? ''}
          onSelect={(label) => form.selectOption(form.currentIndex, label, form.currentQuestion.multiSelect)}
          onOtherTextChange={(text) => form.setOtherText(form.currentIndex, text)}
          onOtherKeyDown={handleOtherKeyDown}
        />

        {/* Footer */}
        <Footer
          showSubmitButton={form.showSubmitButton}
          canSubmit={form.canSubmitCurrent}
          isLastTab={form.isLastTab}
          onSubmit={handleSubmit}
          onCancel={handleCancel}
        />
      </div>
    </div>
  );
};
