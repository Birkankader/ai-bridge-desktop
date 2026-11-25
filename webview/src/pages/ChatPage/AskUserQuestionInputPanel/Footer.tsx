import { useTranslation } from '@/i18n';
import { EscToCancelHint } from '../PromptPanelChrome';
import { Button } from '@/components/Button';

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
        <Button variant="primary" size="lg"
          onClick={onSubmit}
          disabled={!canSubmit}
        >
          {isLastTab ? t('askUserQuestion.submit') : t('askUserQuestion.next')}
        </Button>
      )}
    </div>
  );
};
