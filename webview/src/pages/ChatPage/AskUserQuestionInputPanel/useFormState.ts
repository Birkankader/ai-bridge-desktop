import { useForm, useFieldArray } from 'react-hook-form';

export interface QuestionOption {
  label: string;
  description: string;
}

export interface QuestionItem {
  question: string;
  header: string;
  options: QuestionOption[];
  multiSelect: boolean;
}

interface QuestionField {
  selected: string[];
  otherText: string;
}

interface FormValues {
  questions: QuestionField[];
  currentIndex: number;
}

export function useFormState(questions: QuestionItem[]) {
  const { control, watch, setValue, getValues } = useForm<FormValues>({
    defaultValues: {
      questions: questions.map(() => ({ selected: [], otherText: '' })),
      currentIndex: 0,
    },
  });

  // Manage the questions array with useFieldArray
  useFieldArray({ control, name: 'questions' });

  // Call watch() on everything: guarantees a re-render on any field change
  const formValues = watch();
  const currentIndex = formValues.currentIndex;
  const questionFields = formValues.questions;

  const currentField = questionFields[currentIndex];
  const currentQuestion = questions[currentIndex];

  const isLastTab = currentIndex === questions.length - 1;

  const allOptionsFor = (qIdx: number): QuestionOption[] => [
    ...questions[qIdx].options,
    { label: 'Other', description: '' },
  ];

  const isOtherSelected = (qIdx: number): boolean =>
    questionFields[qIdx]?.selected.includes('Other') ?? false;

  const canSubmitCurrent = (() => {
    if (!currentField || currentField.selected.length === 0) return false;
    if (currentField.selected.includes('Other')) {
      return currentField.otherText.trim().length > 0;
    }
    return true;
  })();

  // Show the Submit button on the last tab or for multiSelect
  const showSubmitButton = isLastTab || currentQuestion?.multiSelect;

  function selectOption(qIdx: number, label: string, multiSelect: boolean) {
    const field = getValues(`questions.${qIdx}`);

    if (label === 'Other') {
      if (multiSelect) {
        const has = field.selected.includes('Other');
        setValue(
          `questions.${qIdx}.selected`,
          has ? field.selected.filter(l => l !== 'Other') : [...field.selected, 'Other'],
        );
      } else {
        setValue(`questions.${qIdx}.selected`, ['Other']);
      }
      return;
    }

    if (multiSelect) {
      const has = field.selected.includes(label);
      setValue(
        `questions.${qIdx}.selected`,
        has ? field.selected.filter(l => l !== label) : [...field.selected, label],
      );
    } else {
      setValue(`questions.${qIdx}.selected`, [label]);

      // Non-last tab + single-select: automatically move to the next tab
      if (!isLastTab) {
        setValue('currentIndex', qIdx + 1);
      }
    }
  }

  function setOtherText(qIdx: number, text: string) {
    setValue(`questions.${qIdx}.otherText`, text);
  }

  function setCurrentIndex(idx: number) {
    setValue('currentIndex', idx);
  }

  function resolveAnswer(qIdx: number): string {
    const field = getValues(`questions.${qIdx}`);
    const parts = field.selected.flatMap(label => {
      if (label === 'Other') {
        const text = field.otherText.trim();
        return text ? [text] : [];
      }
      return [label];
    });
    return parts.join(', ');
  }

  /** Handler for the current tab's Submit/Next button */
  function submitCurrent(): string | null {
    if (!canSubmitCurrent) return null;

    if (!isLastTab) {
      setValue('currentIndex', currentIndex + 1);
      return null;
    }

    // Last tab: combine the answers to all questions and return them
    const allAnswers = questions.map((_, idx) => resolveAnswer(idx));
    return allAnswers.join('\n');
  }

  function buildAnswersRecord(): Record<string, string> {
    const record: Record<string, string> = {};
    questions.forEach((q, idx) => {
      record[q.question] = resolveAnswer(idx);
    });
    return record;
  }

  return {
    currentIndex,
    currentField,
    currentQuestion,
    isLastTab,
    showSubmitButton,
    canSubmitCurrent,
    allOptionsFor,
    isOtherSelected,
    selectOption,
    setOtherText,
    setCurrentIndex,
    submitCurrent,
    buildAnswersRecord,
    questions: questionFields,
  };
}
