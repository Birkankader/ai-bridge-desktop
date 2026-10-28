import { useTranslation } from '@/i18n';
import { EscToCancelHint } from '../PromptPanelChrome';

interface Props {
  showSubmitButton: boolean;
  canSubmit: boolean;
  isLastTab: boolean;
  onSubmit: () => void;
  onCancel: () => void;
}

export const Footer = (props: Props) => {
  const { showSubmitButton, canSubmit, isLastTab, onSubmit, onCancel } = props;
  const { t } = useTranslation('chat');

  return (
    <div className="border-t border-border-default/50 px-3 py-2 flex items-center justify-between">
      <EscToCancelHint
        label={t('askUserQuestion.escToCancel')}
        onCancel={onCancel}
        className="text-text-disabled text-xs"
      />

      {showSubmitButton && (
        <button
          onClick={onSubmit}
          disabled={!canSubmit}
          className="h-8 rounded-[9px] bg-accent-primary px-4 text-[0.9230rem] font-medium text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
        >
          {isLastTab ? t('askUserQuestion.submit') : t('askUserQuestion.next')}
        </button>
      )}
    </div>
  );
};
