import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { PlanStatusLine, latestPlanOf } from '../PlanStatusLine';
import type { NativePlan } from '../PlanStatusLine';

afterEach(cleanup);

const plan = (steps: NativePlan['steps']): NativePlan => ({ type: 'plan_updated', steps });

describe('the plan line above the composer', () => {
  it('says where the plan stands, with the step being worked on', () => {
    render(<PlanStatusLine plan={plan([
      { step: 'Fix the parser', status: 'done' },
      { step: 'Add a failing test', status: 'in_progress' },
      { step: 'Run the suite', status: 'pending' },
    ])} />);
    expect(screen.getByRole('button', { expanded: false })).toHaveTextContent('Plan 1/3');
    expect(screen.getByRole('button', { expanded: false })).toHaveTextContent('Add a failing test');
  });

  it('opens the whole list on click, with a real status per step', () => {
    render(<PlanStatusLine plan={plan([
      { step: 'Fix the parser', status: 'done' },
      { step: 'Add a failing test', status: 'in_progress' },
    ])} />);
    const line = screen.getByRole('button', { expanded: false });
    fireEvent.click(line);
    expect(screen.getByRole('button', { expanded: true })).toBeInTheDocument();
    expect(document.querySelector('[data-plan-list]')).not.toBeNull();
    expect(Array.from(document.querySelectorAll('[data-plan-status]')).map(mark => mark.getAttribute('data-plan-status')))
      .toEqual(['done', 'in_progress']);
  });

  it('leaves nothing behind once every step is done, or when there is no plan', () => {
    const { container } = render(<PlanStatusLine plan={plan([
      { step: 'Fix the parser', status: 'done' },
    ])} />);
    expect(container).toBeEmptyDOMElement();
    const { container: empty } = render(<PlanStatusLine plan={undefined} />);
    expect(empty).toBeEmptyDOMElement();
  });

  it('goes away when the run ended with the plan unfinished', () => {
    const unfinished = plan([
      { step: 'Fix the parser', status: 'done' },
      { step: 'Add a failing test', status: 'in_progress' },
    ]);
    expect(render(<PlanStatusLine plan={unfinished} active={false} />).container).toBeEmptyDOMElement();
    expect(render(<PlanStatusLine plan={unfinished} active />).container).not.toBeEmptyDOMElement();
  });

  it('reads the last plan recorded in the conversation', () => {
    const older = plan([{ step: 'Old', status: 'pending' }]);
    const newer = plan([{ step: 'New', status: 'in_progress' }]);
    expect(latestPlanOf([{ nativePlan: older }, { nativePlan: newer }, {}])).toBe(newer);
    expect(latestPlanOf([{}])).toBeUndefined();
  });
});
