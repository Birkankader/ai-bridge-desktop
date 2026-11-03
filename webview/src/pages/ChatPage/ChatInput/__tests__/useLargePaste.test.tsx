import { beforeEach, describe, expect, it, vi } from 'vitest';
import { renderHook } from '@testing-library/react';
import { MessageType } from '@/shared';
import { ATTACHMENT_LIMITS } from '@/types/attachment';
import { LARGE_PASTE_CHARACTERS, isLargePaste, useLargePaste } from '../hooks/useLargePaste';

const toaster = vi.hoisted(() => ({ error: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toaster }));

const attach = vi.fn();

function hook(send: ReturnType<typeof vi.fn>) {
  return renderHook(() => useLargePaste(send as never, attach)).result.current;
}

describe('a very large paste', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('starts at the threshold; anything shorter goes in the box', () => {
    expect(isLargePaste('x'.repeat(LARGE_PASTE_CHARACTERS - 1))).toBe(false);
    expect(isLargePaste('x'.repeat(LARGE_PASTE_CHARACTERS))).toBe(true);
  });

  it('is saved by the core and attached as the file it became', async () => {
    const send = vi.fn(async () => ({ status: 'ok', path: '/home/.ai-bridge/pastes/p.txt', fileName: 'p.txt' }));
    await hook(send)('çok uzun');
    expect(send).toHaveBeenCalledWith(MessageType.SAVE_PASTED_TEXT, { text: 'çok uzun' });
    // Bytes, not characters: `ç` takes two.
    expect(attach).toHaveBeenCalledWith('/home/.ai-bridge/pastes/p.txt', 'p.txt', 9);
    expect(toaster.error).not.toHaveBeenCalled();
  });

  it('says so and attaches nothing when the core could not save it', async () => {
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {});
    await hook(vi.fn(async () => ({ status: 'error', error: 'disk full' })))('text');
    await hook(vi.fn(async () => {
      throw new Error('gone');
    }))('text');
    expect(attach).not.toHaveBeenCalled();
    expect(toaster.error).toHaveBeenCalledTimes(2);
    expect(toaster.error).toHaveBeenCalledWith('Could not save the pasted text as an attachment.');
    quiet.mockRestore();
  });

  it('is refused over the attachment limit, without asking the core', async () => {
    const send = vi.fn();
    await hook(send)('x'.repeat(ATTACHMENT_LIMITS.MAX_FILE_SIZE + 1));
    expect(send).not.toHaveBeenCalled();
    expect(attach).not.toHaveBeenCalled();
    expect(toaster.error).toHaveBeenCalledTimes(1);
  });
});
