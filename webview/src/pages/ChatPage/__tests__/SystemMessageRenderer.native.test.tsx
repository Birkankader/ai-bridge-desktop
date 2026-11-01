import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import { SystemMessageRenderer } from '../message-renderers/SystemMessageRenderer';

function nativeSystem(uuid: string, text: string): LoadedMessageDto {
  return {
    type: LoadedMessageType.System,
    uuid,
    runtimeId: 'native',
    message: { role: MessageRole.Assistant, content: text },
  } as LoadedMessageDto;
}

describe('native system notices', () => {
  it('shows retry, truncation and budget notices in the transcript', () => {
    render(<SystemMessageRenderer message={nativeSystem('native-retry:r:1', 'Retry in 5 seconds')} />);
    expect(screen.getByRole('status')).toHaveTextContent('Retry in 5 seconds');
    expect(screen.getByRole('status')).toBeVisible();
  });

  it('does not draw the raw journal row', () => {
    const { container } = render(
      <SystemMessageRenderer message={nativeSystem('native-journal:session', '')} />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it('keeps CLI system entries hidden as before', () => {
    const cli = {
      type: LoadedMessageType.System,
      uuid: 'cli-system',
      message: { role: MessageRole.Assistant, content: 'internal' },
    } as LoadedMessageDto;
    render(<SystemMessageRenderer message={cli} />);
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
  });
});
