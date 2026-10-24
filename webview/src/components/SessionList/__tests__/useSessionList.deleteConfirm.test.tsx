import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { i18n } from '@/i18n';
import { useSessionList } from '../useSessionList';

const { confirm, deleteSession, sessionContext } = vi.hoisted(() => {
  const deleteSession = vi.fn();
  return {
    confirm: vi.fn(),
    deleteSession,
    // Stable identity: the hook lists these in effect and callback deps.
    sessionContext: {
      sessions: [{ id: 's1', title: 'Fix CI' }],
      currentSessionId: null,
      deleteSession,
      renameSession: vi.fn(),
      loadMoreSessions: vi.fn(),
      loadAllSessions: vi.fn(),
      hasMoreSessions: false,
    },
  };
});

vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => sessionContext }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({
  useConfirmDialog: () => ({ confirmDialog: null, confirm }),
}));

describe('useSessionList — delete confirmation text', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    confirm.mockResolvedValue(true);
  });

  afterEach(async () => {
    await act(() => i18n.changeLanguage('en'));
  });

  it('asks with the session title, in translated labels', async () => {
    const { result } = renderHook(() => useSessionList());

    await act(() => result.current.handleDeleteSession('s1'));

    expect(confirm).toHaveBeenCalledTimes(1);
    expect(confirm).toHaveBeenCalledWith({
      title: 'Delete session',
      message: 'Are you sure you want to delete "Fix CI"?',
      confirmLabel: 'Delete',
      cancelLabel: 'Cancel',
      variant: 'danger',
    });
  });

  it('names the id when the session is not in the list', async () => {
    const { result } = renderHook(() => useSessionList());

    await act(() => result.current.handleDeleteSession('gone'));

    expect(confirm.mock.calls[0][0].message).toBe('Are you sure you want to delete "gone"?');
  });

  it('deletes only after the user confirmed', async () => {
    const { result } = renderHook(() => useSessionList());

    confirm.mockResolvedValueOnce(false);
    await act(() => result.current.handleDeleteSession('s1'));
    expect(deleteSession).not.toHaveBeenCalled();

    confirm.mockResolvedValueOnce(true);
    await act(() => result.current.handleDeleteSession('s1'));
    expect(deleteSession).toHaveBeenCalledExactlyOnceWith('s1');
  });

  it('follows the interface language', async () => {
    await act(() => i18n.changeLanguage('de'));
    const { result } = renderHook(() => useSessionList());

    await act(() => result.current.handleDeleteSession('s1'));

    const options = confirm.mock.calls[0][0];
    expect(options.title).not.toBe('Delete session');
    expect(options.message).not.toBe('Are you sure you want to delete "Fix CI"?');
    expect(options.message).toContain('Fix CI');
    expect(options.confirmLabel).not.toBe('Delete');
    expect(options.cancelLabel).not.toBe('Cancel');
  });
});
