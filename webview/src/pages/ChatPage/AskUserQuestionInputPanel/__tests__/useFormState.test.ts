import { describe, expect, it } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { useFormState, type QuestionItem } from '../useFormState';

const SINGLE: QuestionItem = {
  question: 'Which database?',
  header: 'Database',
  multiSelect: false,
  options: [
    { label: 'Postgres', description: 'Relational' },
    { label: 'SQLite', description: 'Embedded' },
  ],
};

const MULTI: QuestionItem = {
  question: 'Which checks to run?',
  header: 'Checks',
  multiSelect: true,
  options: [
    { label: 'Lint', description: '' },
    { label: 'Tests', description: '' },
    { label: 'Types', description: '' },
  ],
};

const QUESTIONS = [SINGLE, MULTI];

function setup(questions: QuestionItem[] = QUESTIONS) {
  return renderHook(() => useFormState(questions));
}

describe('useFormState - initial state', () => {
  it('starts on the first tab with nothing selected, so nothing can be submitted yet', () => {
    const { result } = setup();

    expect(result.current.currentIndex).toBe(0);
    expect(result.current.currentQuestion).toBe(SINGLE);
    expect(result.current.canSubmitCurrent).toBe(false);
    expect(result.current.isLastTab).toBe(false);
    expect(result.current.questions).toEqual([
      { selected: [], otherText: '' },
      { selected: [], otherText: '' },
    ]);
  });

  it('submitting with nothing selected does nothing', () => {
    const { result } = setup([SINGLE]);

    expect(result.current.submitCurrent()).toBeNull();
    expect(result.current.currentIndex).toBe(0);
  });

  it('shows the Submit button on the last tab and on any multi-select tab, but not on a single-select tab before the end', () => {
    const { result } = setup();
    expect(result.current.showSubmitButton).toBe(false);

    act(() => result.current.setCurrentIndex(1));

    expect(result.current.isLastTab).toBe(true);
    expect(result.current.showSubmitButton).toBe(true);

    const multiFirst = setup([MULTI, SINGLE]);
    expect(multiFirst.result.current.isLastTab).toBe(false);
    expect(multiFirst.result.current.showSubmitButton).toBe(true);
  });
});

describe('useFormState - options', () => {
  it('appends "Other" to the question\'s own options without touching them', () => {
    const { result } = setup();

    expect(result.current.allOptionsFor(0).map(option => option.label)).toEqual(['Postgres', 'SQLite', 'Other']);
    expect(result.current.allOptionsFor(1).map(option => option.label)).toEqual(['Lint', 'Tests', 'Types', 'Other']);
    expect(result.current.allOptionsFor(0)[2]).toEqual({ label: 'Other', description: '' });
    expect(SINGLE.options).toHaveLength(2);
  });
});

describe('useFormState - single select', () => {
  it('moves on to the next tab as soon as an option is picked on a non-last tab', () => {
    const { result } = setup();

    act(() => result.current.selectOption(0, 'SQLite', false));

    expect(result.current.questions[0]!.selected).toEqual(['SQLite']);
    expect(result.current.currentIndex).toBe(1);
  });

  it('replaces the previous choice instead of adding to it', () => {
    const { result } = setup([SINGLE]);

    act(() => result.current.selectOption(0, 'Postgres', false));
    act(() => result.current.selectOption(0, 'SQLite', false));

    expect(result.current.questions[0]!.selected).toEqual(['SQLite']);
  });

  it('stays on the last tab after a pick, ready to submit', () => {
    const { result } = setup([SINGLE]);

    act(() => result.current.selectOption(0, 'Postgres', false));

    expect(result.current.currentIndex).toBe(0);
    expect(result.current.canSubmitCurrent).toBe(true);
  });

  it('does not auto-advance after "Other": the user still has to type the answer', () => {
    const { result } = setup();

    act(() => result.current.selectOption(0, 'Other', false));

    expect(result.current.questions[0]!.selected).toEqual(['Other']);
    expect(result.current.currentIndex).toBe(0);
    expect(result.current.isOtherSelected(0)).toBe(true);
  });

  it('picking a listed option after "Other" drops "Other"', () => {
    const { result } = setup([SINGLE]);

    act(() => result.current.selectOption(0, 'Other', false));
    act(() => result.current.selectOption(0, 'Postgres', false));

    expect(result.current.isOtherSelected(0)).toBe(false);
    expect(result.current.questions[0]!.selected).toEqual(['Postgres']);
  });
});

describe('useFormState - multi select', () => {
  function onSecondTab() {
    const hook = setup();
    act(() => hook.result.current.setCurrentIndex(1));
    return hook;
  }

  it('toggles each option on and off independently, keeping the order picked', () => {
    const { result } = onSecondTab();

    act(() => result.current.selectOption(1, 'Tests', true));
    act(() => result.current.selectOption(1, 'Lint', true));
    expect(result.current.questions[1]!.selected).toEqual(['Tests', 'Lint']);

    act(() => result.current.selectOption(1, 'Tests', true));
    expect(result.current.questions[1]!.selected).toEqual(['Lint']);

    act(() => result.current.selectOption(1, 'Lint', true));
    expect(result.current.questions[1]!.selected).toEqual([]);
    expect(result.current.canSubmitCurrent).toBe(false);
  });

  it('never auto-advances', () => {
    const multiFirst = setup([MULTI, SINGLE]);

    act(() => multiFirst.result.current.selectOption(0, 'Lint', true));

    expect(multiFirst.result.current.currentIndex).toBe(0);
  });

  it('toggles "Other" alongside the listed options', () => {
    const { result } = onSecondTab();

    act(() => result.current.selectOption(1, 'Lint', true));
    act(() => result.current.selectOption(1, 'Other', true));
    expect(result.current.questions[1]!.selected).toEqual(['Lint', 'Other']);

    act(() => result.current.selectOption(1, 'Other', true));
    expect(result.current.questions[1]!.selected).toEqual(['Lint']);
    expect(result.current.isOtherSelected(1)).toBe(false);
  });

  it('keeps each question\'s selection to itself', () => {
    const { result } = onSecondTab();

    act(() => result.current.selectOption(1, 'Types', true));

    expect(result.current.questions[0]!.selected).toEqual([]);
    expect(result.current.questions[1]!.selected).toEqual(['Types']);
  });
});

describe('useFormState - "Other" text', () => {
  it('cannot be submitted until some non-blank text is typed', () => {
    const { result } = setup([SINGLE]);
    act(() => result.current.selectOption(0, 'Other', false));
    expect(result.current.canSubmitCurrent).toBe(false);

    act(() => result.current.setOtherText(0, '   '));
    expect(result.current.canSubmitCurrent).toBe(false);

    act(() => result.current.setOtherText(0, 'MySQL'));
    expect(result.current.canSubmitCurrent).toBe(true);
  });

  it('ignores typed text while "Other" is not selected', () => {
    const { result } = setup([SINGLE]);

    act(() => result.current.setOtherText(0, 'MySQL'));
    expect(result.current.canSubmitCurrent).toBe(false);

    act(() => result.current.selectOption(0, 'Postgres', false));
    expect(result.current.canSubmitCurrent).toBe(true);
    expect(result.current.submitCurrent()).toBe('Postgres');
  });
});

describe('useFormState - submitting', () => {
  it('on a non-last tab moves to the next tab and returns nothing yet', () => {
    const multiFirst = setup([MULTI, SINGLE]);
    act(() => multiFirst.result.current.selectOption(0, 'Lint', true));

    let outcome: string | null = 'unset';
    act(() => { outcome = multiFirst.result.current.submitCurrent(); });

    expect(outcome).toBeNull();
    expect(multiFirst.result.current.currentIndex).toBe(1);
  });

  it('on the last tab returns every answer, one per line, in question order', () => {
    const { result } = setup();
    act(() => result.current.selectOption(0, 'SQLite', false)); // advances to the multi tab
    act(() => result.current.selectOption(1, 'Lint', true));
    act(() => result.current.selectOption(1, 'Types', true));

    let outcome: string | null = null;
    act(() => { outcome = result.current.submitCurrent(); });

    expect(outcome).toBe('SQLite\nLint, Types');
  });

  it('replaces "Other" by its trimmed text, also among several multi answers', () => {
    const { result } = setup();
    act(() => result.current.selectOption(0, 'Other', false));
    act(() => result.current.setOtherText(0, '  MySQL  '));
    act(() => result.current.setCurrentIndex(1));
    act(() => result.current.selectOption(1, 'Tests', true));
    act(() => result.current.selectOption(1, 'Other', true));
    act(() => result.current.setOtherText(1, ' e2e '));

    let outcome: string | null = null;
    act(() => { outcome = result.current.submitCurrent(); });

    expect(outcome).toBe('MySQL\nTests, e2e');
  });

  it('cannot submit the last tab while its "Other" text is blank', () => {
    const { result } = setup([SINGLE]);
    act(() => result.current.selectOption(0, 'Other', false));

    expect(result.current.submitCurrent()).toBeNull();
  });

  // The TabBar lets the user jump straight to the last tab, where canSubmitCurrent only looks at that tab.
  it('refuses to submit on the last tab while an earlier question is still unanswered, and goes back to it', () => {
    const { result } = setup();
    act(() => result.current.setCurrentIndex(1));
    act(() => result.current.selectOption(1, 'Lint', true));
    expect(result.current.canSubmitCurrent).toBe(true);

    let outcome: string | null = 'unset';
    act(() => { outcome = result.current.submitCurrent(); });

    expect(outcome).toBeNull();
    expect(result.current.currentIndex).toBe(0);
  });

  it('goes back to the first open question, also when its "Other" text is still blank', () => {
    const { result } = setup([SINGLE, SINGLE, MULTI]);
    act(() => result.current.selectOption(0, 'Other', false));
    act(() => result.current.setCurrentIndex(2));
    act(() => result.current.selectOption(2, 'Tests', true));

    let outcome: string | null = 'unset';
    act(() => { outcome = result.current.submitCurrent(); });

    expect(outcome).toBeNull();
    expect(result.current.currentIndex).toBe(0);
  });

  it('submits from the last tab once the earlier question has been answered after all', () => {
    const { result } = setup();
    act(() => result.current.setCurrentIndex(1));
    act(() => result.current.selectOption(1, 'Lint', true));
    act(() => { result.current.submitCurrent(); });
    expect(result.current.currentIndex).toBe(0);

    act(() => result.current.selectOption(0, 'SQLite', false)); // advances to the multi tab

    let outcome: string | null = null;
    act(() => { outcome = result.current.submitCurrent(); });
    expect(outcome).toBe('SQLite\nLint');
  });
});

describe('useFormState - answers record', () => {
  it('maps each question text to its resolved answer', () => {
    const { result } = setup();
    act(() => result.current.selectOption(0, 'Other', false));
    act(() => result.current.setOtherText(0, ' MySQL '));
    act(() => result.current.setCurrentIndex(1));
    act(() => result.current.selectOption(1, 'Lint', true));
    act(() => result.current.selectOption(1, 'Tests', true));

    expect(result.current.buildAnswersRecord()).toEqual({
      'Which database?': 'MySQL',
      'Which checks to run?': 'Lint, Tests',
    });
  });

  it('gives an empty answer for a question nobody answered', () => {
    const { result } = setup();

    expect(result.current.buildAnswersRecord()).toEqual({
      'Which database?': '',
      'Which checks to run?': '',
    });
  });

  it('drops a selected "Other" whose text was never typed', () => {
    const { result } = setup([SINGLE]);
    act(() => result.current.selectOption(0, 'Other', false));

    expect(result.current.buildAnswersRecord()).toEqual({ 'Which database?': '' });
  });
});
