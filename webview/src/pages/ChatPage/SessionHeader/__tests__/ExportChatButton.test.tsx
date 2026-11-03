import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { ExportChatButton } from '../ExportChatButton';

const session = vi.hoisted(() => ({ currentSessionId: 's1' as string | null }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => session }));

afterEach(cleanup);

describe('ExportChatButton', () => {
  it('asks the chat page for an export', () => {
    const heard = vi.fn();
    window.addEventListener('export-chat', heard);
    session.currentSessionId = 's1';
    render(<ExportChatButton />);
    fireEvent.click(screen.getByRole('button', { name: 'Export as Markdown' }));
    expect(heard).toHaveBeenCalledTimes(1);
    window.removeEventListener('export-chat', heard);
  });

  it('is off in a chat that has no id yet', () => {
    session.currentSessionId = null;
    render(<ExportChatButton />);
    expect(screen.getByRole('button', { name: 'Export as Markdown' })).toBeDisabled();
  });
});
