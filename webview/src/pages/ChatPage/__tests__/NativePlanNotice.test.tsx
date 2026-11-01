import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { LoadedMessageType } from '@/dto/common';
import { SystemMessageRenderer } from '../message-renderers/SystemMessageRenderer';
import { i18n } from '@/i18n';

afterEach(cleanup);

describe('native plan notice', () => {
  it('renders the latest plan steps without an apply button outside plan mode', () => {
    const { container } = render(<SystemMessageRenderer message={{
      type: LoadedMessageType.System,
      runtimeId: 'native',
      uuid: 'native-plan',
      nativePlan: {
        type: 'plan_updated',
        steps: [
          { step: 'Inspect the parser', status: 'done' },
          { step: 'Apply the fix', status: 'in_progress' },
        ],
      },
    }} />);
    // The notice sits in the transcript column, titled by the gutter.
    expect(container.querySelector('[data-entry]')).not.toBeNull();
    expect(screen.getByText(i18n.t('native.plan.title', { ns: 'chat' }))).toBeVisible();
    expect(screen.getByText('Inspect the parser')).toBeVisible();
    expect(screen.getByText('Apply the fix')).toBeVisible();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });

  it('draws a real status glyph per step with its name for assistive tech, never ASCII brackets', () => {
    const { container } = render(<SystemMessageRenderer message={{
      type: LoadedMessageType.System,
      runtimeId: 'native',
      uuid: 'native-plan',
      nativePlan: {
        type: 'plan_updated',
        steps: [
          { step: 'Inspect the parser', status: 'done' },
          { step: 'Apply the fix', status: 'in_progress' },
          { step: 'Add a test', status: 'pending' },
        ],
      },
    }} />);
    const marks = Array.from(container.querySelectorAll('[data-plan-status]'));
    expect(marks.map(mark => mark.getAttribute('data-plan-status'))).toEqual(['done', 'in_progress', 'pending']);
    for (const mark of marks) {
      expect(mark.querySelector('svg')).not.toBeNull();
      expect(mark.querySelector('.sr-only')).not.toBeNull();
    }
    expect(screen.getByText(i18n.t('native.plan.status.done', { ns: 'chat' }))).toBeInTheDocument();
    expect(container.textContent).not.toMatch(/\[[x~ ]\]/);
  });
});
