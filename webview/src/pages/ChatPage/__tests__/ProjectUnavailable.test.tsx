import { expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { OPEN_FOLDER_EVENT, OPEN_FOLDERLESS_CHAT_EVENT } from '@/components/AppShell/railState';
import { ProjectUnavailable } from '../ProjectUnavailable';

vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ projectError: 'os error 2' }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/missing' }) }));

it('names the missing folder, keeps the diagnostic folded and offers both recovery paths', () => {
  const choose = vi.fn();
  const noFolder = vi.fn();
  window.addEventListener(OPEN_FOLDER_EVENT, choose, { once: true });
  window.addEventListener(OPEN_FOLDERLESS_CHAT_EVENT, noFolder, { once: true });
  render(<ProjectUnavailable />);
  expect(screen.getByRole('alert')).toHaveTextContent('/missing');
  expect(screen.getByText('os error 2').closest('details')).not.toHaveAttribute('open');
  fireEvent.click(screen.getByRole('button', { name: 'Choose another folder' }));
  expect(choose).toHaveBeenCalledOnce();
  expect(noFolder).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: 'Start a chat without a project' }));
  expect(noFolder).toHaveBeenCalledOnce();
});
