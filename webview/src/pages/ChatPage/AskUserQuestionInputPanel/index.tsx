import { useCallback, useEffect, useRef, KeyboardEvent } from 'react';
import toast from 'react-hot-toast';
import { i18n } from '@/i18n';
import { PendingAskUserQuestion } from '@/hooks/usePendingAskUserQuestion';
import { useApi } from '@/contexts/ApiContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { isMobile } from '@/config/environment';
import { useCardEscape } from '@/components/escapeLayer';
import { draftInProgressElsewhere } from '@/utils/typingTarget';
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
  /**
   * A question from the built-in agent: answered through its pending tool request. The card leaves
   * when the core has it, so a failed answer needs no restore; the core's reason is shown instead.
   */
  native?: {
    answer: (answers: Record<string, string>) => Promise<void>;
    decline: () => Promise<void>;
    error?: string;
  };
}

export const AskUserQuestionInputPanel = (props: Props) => {
  const { toolUse, controlRequestId, onDismiss, onRestore, native } = props;
  const api = useApi();
  const { stop } = useChatStreamContext();
  const panelRef = useRef<HTMLDivElement>(null);
  // Both the open card and its collapsed bar sit inside this, so Escape is
  // aimed at the card either way (panelRef is only the open card).
  const rootRef = useRef<HTMLDivElement>(null);

  const questions = toolUse.input.questions;

  const form = useFormState(questions);
  const { collapsed, toggle: toggleCollapsed, expand } = useCollapsiblePanel();

  const questionText = form.currentQuestion.header
    ? form.currentQuestion.question
    : undefined;

  const nativeError = native?.error;
  useEffect(() => {
    if (nativeError) toast.error(nativeError);
  }, [nativeError]);

  const handleCancel = useCallback(() => {
    if (native) {
      void native.decline();
    } else if (controlRequestId) {
      api.tools.deny(toolUse.id, controlRequestId).catch((error) => reportResponseFailure(error, onRestore));
    }
    stop();
    onDismiss();
  }, [toolUse.id, controlRequestId, api, onDismiss, onRestore, stop, native]);

  // Esc: deny and stop, but only when nothing else that takes Escape is open
  // (a picker, the drawer, a dialog, a mention list) and the key is aimed at the
  // card: focus inside it, or nowhere. Typing in the composer is not a request
  // to cancel the question.
  useCardEscape(rootRef, handleCancel);

  // Auto-focus panel on mount, unless a draft is being written somewhere else:
  // the card appears while the composer is in use, and taking focus then would
  // send the next keystrokes to the card.
  useEffect(() => {
    if (draftInProgressElsewhere(panelRef.current)) return;
    panelRef.current?.focus();
  }, []);

  const handleSubmit = () => {
    const result = form.submitCurrent();
    if (result !== null) {
      if (native) {
        void native.answer(form.buildAnswersRecord());
        return;
      }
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
      <div ref={rootRef} className="w-full">
        <CollapsedSummaryBar title={summaryTitle} onExpand={expand} />
      </div>
    );
  }

  return (
    <div ref={rootRef}>
      {/* The card of board 2A (see ApprovalPanel): amber edge, it is waiting on you. */}
      <div
        ref={panelRef}
        tabIndex={-1}
        className="relative rounded-[14px] border border-state-pending-border bg-surface-raised shadow-token-md outline-none"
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
              <p className="m-0 font-prose text-[1.1538rem] font-semibold leading-[1.3] text-text-primary">{questionText}</p>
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
