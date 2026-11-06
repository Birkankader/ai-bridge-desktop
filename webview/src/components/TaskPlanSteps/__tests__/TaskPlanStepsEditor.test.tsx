import { useState } from 'react';
import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { NativeTaskPlan } from '@/shared';
import { TaskPlanStepsEditor, type TaskPlanStepsEditorProps } from '..';

afterEach(cleanup);

const step = (id: string, patch: Partial<NativeTaskPlan['steps'][number]> = {}) => ({
  id, title: `Step ${id}`, prompt: '', context: '', scope: [] as string[], read_only: false,
  depends_on: [] as string[], base: 'source', locked: false, ...patch,
});

let latest: NativeTaskPlan;
function Harness({ initial, ...rest }: Partial<TaskPlanStepsEditorProps> & { initial: NativeTaskPlan }) {
  const [plan, setPlan] = useState(initial);
  latest = plan;
  return <TaskPlanStepsEditor agents={[{ name: 'reviewer' }]} {...rest} value={plan} onChange={setPlan} />;
}

describe('TaskPlanStepsEditor', () => {
  it('adds, edits and removes steps, cleaning up what depended on a removed one', () => {
    render(<Harness initial={{ goal: '', steps: [step('a'), step('b', { depends_on: ['a'], base: 'a' })] }} />);
    fireEvent.click(screen.getByRole('button', { name: 'Add a step' }));
    expect(latest.steps.map(s => s.id)).toEqual(['a', 'b', 'step-3']);
    fireEvent.change(screen.getByLabelText('Title of step step-3'), { target: { value: 'New' } });
    expect(latest.steps[2].title).toBe('New');
    fireEvent.click(screen.getByLabelText('Delete step a'));
    expect(latest.steps[0]).toMatchObject({ id: 'b', depends_on: [], base: 'source' });
  });

  it('offers no dependency that would make a loop, and keeps one already set', () => {
    render(<Harness initial={{ goal: '', steps: [step('a'), step('b', { depends_on: ['a'] }), step('c', { depends_on: ['b'] })] }} />);
    const waits = (id: string) => Array.from(document.querySelectorAll(`[data-plan-step="${id}"] fieldset input[type="checkbox"]`))
      .map(box => box.closest('label')!.textContent);
    expect(waits('a')).toEqual([]);
    expect(waits('b')).toEqual(['a']);
    expect(waits('c')).toEqual(['a', 'b']);
  });

  it('hides the Steps label when asked', () => {
    const { rerender } = render(<Harness initial={{ goal: '', steps: [step('a')] }} />);
    expect(screen.getByRole('heading', { name: 'Steps' })).toBeInTheDocument();
    rerender(<Harness initial={{ goal: '', steps: [step('a')] }} stepsLabel={false} />);
    expect(screen.queryByRole('heading', { name: 'Steps' })).toBeNull();
  });

  it('hides locks, scope and the goal when switched off', () => {
    render(<Harness initial={{ goal: 'g', steps: [step('a')] }} locks={false} scope={false} showGoal={false} />);
    expect(document.querySelector('[data-plan-scope]')).toBeNull();
    expect(screen.queryByLabelText('Goal')).toBeNull();
    expect(screen.queryByLabelText(/Lock step/)).toBeNull();
    expect(screen.getByRole('combobox')).toBeInTheDocument();
  });
});
