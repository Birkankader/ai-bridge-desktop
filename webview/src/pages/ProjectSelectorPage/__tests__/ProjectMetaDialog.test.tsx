import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';

vi.mock('@/i18n', () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { ProjectMetaDialog } from '../ProjectMetaDialog';

function renderDialog() {
  const onConfirm = vi.fn();
  const onCancel = vi.fn();
  render(
    <ProjectMetaDialog realName="ai-bridge" initialName="Bridge" initialDescription="" onConfirm={onConfirm} onCancel={onCancel} />,
  );
  return { onConfirm, onCancel };
}

describe('ProjectMetaDialog', () => {
  it('is a labelled modal dialog that starts in the name field with its text selected', () => {
    renderDialog();
    const dialog = screen.getByRole('dialog', { name: 'editDialog.title' });
    expect(dialog.getAttribute('aria-modal')).toBe('true');
    const name = screen.getByPlaceholderText('ai-bridge') as HTMLInputElement;
    expect(document.activeElement).toBe(name);
    expect([name.selectionStart, name.selectionEnd]).toEqual([0, 'Bridge'.length]);
  });

  it('cancels on Escape without saving', () => {
    const { onCancel, onConfirm } = renderDialog();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it('saves the trimmed name and description on Enter in the name field', () => {
    const { onConfirm } = renderDialog();
    const name = screen.getByPlaceholderText('ai-bridge');
    fireEvent.change(name, { target: { value: '  Bridge app  ' } });
    fireEvent.change(screen.getByPlaceholderText('editDialog.descriptionPlaceholder'), { target: { value: ' notes ' } });
    fireEvent.keyDown(name, { key: 'Enter' });
    expect(onConfirm).toHaveBeenCalledWith('Bridge app', 'notes');
  });
});
