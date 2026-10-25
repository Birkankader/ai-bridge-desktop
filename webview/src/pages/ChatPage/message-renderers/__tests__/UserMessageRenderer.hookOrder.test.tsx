import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { LoadedMessageDto } from '../../../../types';
import { LoadedMessageType, toInstance } from '../../../../dto/common';

// No provider is mounted here; the renderer only needs an empty CLI config.
vi.mock('@/contexts/CliConfigContext', () => ({
  useCliConfig: () => ({ controlResponse: null }),
}));
vi.mock('../PeerAgentMessageRenderer', () => ({
  PeerAgentMessageRenderer: () => <div>peer report</div>,
}));

import { UserMessageRenderer } from '../UserMessageRenderer';

function userMessage(extra: Record<string, unknown> = {}): LoadedMessageDto {
  return toInstance(LoadedMessageDto, {
    type: LoadedMessageType.User,
    uuid: 'u-hooks',
    message: { role: 'user', content: 'hello there' },
    ...extra,
  });
}

describe('UserMessageRenderer hook order', () => {
  it('keeps its hooks in order when the same entry becomes a peer report', () => {
    const { rerender } = render(<UserMessageRenderer message={userMessage()} />);
    expect(screen.getByText('hello there')).toBeInTheDocument();

    rerender(<UserMessageRenderer message={userMessage({ origin: { kind: 'peer' } })} />);
    expect(screen.getByText('peer report')).toBeInTheDocument();
  });
});
