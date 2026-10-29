import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { LoadedMessageType } from '@/dto/common';
import { SystemMessageRenderer } from '../message-renderers/SystemMessageRenderer';
import { i18n } from '@/i18n';

afterEach(cleanup);

describe('native plan notice', () => {
  it('renders the latest plan steps without an apply button outside plan mode', () => {
    render(<SystemMessageRenderer message={{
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
    expect(screen.getByRole('status')).toHaveTextContent(i18n.t('native.plan.title', { ns: 'chat' }));
    expect(screen.getByText('Inspect the parser')).toBeVisible();
    expect(screen.getByText('Apply the fix')).toBeVisible();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });
});
