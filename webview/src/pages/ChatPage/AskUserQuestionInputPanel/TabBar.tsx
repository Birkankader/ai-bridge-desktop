import { useTranslation } from '@/i18n';
import { Tabs } from '@/components/Tabs';
import { QuestionItem } from './useFormState';

interface Props {
  questions: QuestionItem[];
  currentIndex: number;
  onTabClick: (idx: number) => void;
}

/** The questions of one card, a tab each; the arrow keys move between them. */
export const TabBar = (props: Props) => {
  const { questions, currentIndex, onTabClick } = props;
  const { t } = useTranslation('chat');

  return (
    <Tabs
      look="underline"
      label={t('askUserQuestion.questions')}
      className="overflow-x-auto"
      value={String(currentIndex)}
      onSelect={(id) => onTabClick(Number(id))}
      items={questions.map((q, idx) => ({ id: String(idx), label: q.header || q.question }))}
    />
  );
};
