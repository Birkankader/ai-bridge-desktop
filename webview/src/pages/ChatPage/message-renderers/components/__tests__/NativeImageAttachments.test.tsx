import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { MessageType } from '@/shared';
import { NativeImageAttachments } from '../NativeImageAttachments';

const mocks = vi.hoisted(() => ({ send: vi.fn(), workingDir: '/work' as string | null }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: mocks.send, isConnected: true }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => ({ workingDirectory: mocks.workingDir }),
}));

const record = (name: string) => ({
  type: 'image' as const, fileName: name, mimeType: 'image/png', path: `images/${name}`, sha256: `hash-${name}`, bytes: 3,
});
const mount = (names: string[], sessionId: string | undefined = 'session') => render(
  <QueryClientProvider client={createTestQueryClient()}>
    <NativeImageAttachments images={names.map(record)} sessionId={sessionId} />
  </QueryClientProvider>,
);

beforeEach(() => {
  vi.clearAllMocks();
  mocks.workingDir = '/work';
  mocks.send.mockResolvedValue({ mimeType: 'image/png', base64: 'AAAA' });
});

describe('NativeImageAttachments', () => {
  it('asks for the journaled record and draws the stored image', async () => {
    mount(['dot.png']);
    const image = await screen.findByRole('img');
    expect(image).toHaveAttribute('src', 'data:image/png;base64,AAAA');
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_IMAGE, {
      workingDir: '/work', sessionId: 'session', path: 'images/dot.png', sha256: 'hash-dot.png', bytes: 3,
    });
  });

  it('shows the name of an image that can no longer be read, beside the ones that can', async () => {
    mocks.send.mockImplementation(async (_type: string, payload: { path: string }) => {
      if (payload.path === 'images/gone.png') throw new Error('This image is no longer available.');
      return { mimeType: 'image/png', base64: 'AAAA' };
    });
    mount(['dot.png', 'gone.png']);
    expect(await screen.findByText('gone.png')).toBeVisible();
    await waitFor(() => expect(screen.getAllByRole('img')).toHaveLength(1));
  });

  it('holds the space while the image loads and does not guess a name yet', () => {
    mocks.send.mockReturnValue(new Promise(() => {}));
    const { container } = mount(['dot.png']);
    expect(container.querySelector('.animate-pulse')).not.toBeNull();
    expect(screen.queryByText('dot.png')).toBeNull();
  });

  it('shows the name without asking when the chat has no project to read from', () => {
    mocks.workingDir = null;
    mount(['dot.png']);
    expect(screen.getByText('dot.png')).toBeVisible();
    expect(mocks.send).not.toHaveBeenCalled();
  });
});
