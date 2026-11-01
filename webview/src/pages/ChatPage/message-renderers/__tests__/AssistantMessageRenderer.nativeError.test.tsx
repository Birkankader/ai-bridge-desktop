import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { LoadedMessageDto } from '../../../../types';
import { LoadedMessageType, toInstance } from '../../../../dto/common';

// The tool cards and the harness name are not what is under test here.
vi.mock('../ToolRenderer', () => ({ ToolRenderer: () => null }));
vi.mock('@/hooks/useChatHarness', () => ({ useChatHarness: () => 'native', agentName: () => 'AI Bridge' }));

import { AssistantMessageRenderer } from '../AssistantMessageRenderer';

/**
 * A failed native turn used to read twice: this row (with its action) and the stream error banner
 * under the transcript. The row is the one place it is shown, and the way out sits beside it.
 */
describe('AssistantMessageRenderer — a failed native turn', () => {
  it('shows the exact error once, with the switch-model action in the same row', () => {
    const message = toInstance(LoadedMessageDto, {
      type: LoadedMessageType.Assistant,
      uuid: 'native-error:7',
      runtimeId: 'native',
      timestamp: '2026-10-31T09:00:00.000Z',
      message: { role: 'assistant', content: 'Provider repeated a tool call ID; execution stopped.' },
    });
    render(<AssistantMessageRenderer message={message} />);
    expect(screen.getAllByText('Provider repeated a tool call ID; execution stopped.')).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Switch model…' })).toBeInTheDocument();
  });
});
