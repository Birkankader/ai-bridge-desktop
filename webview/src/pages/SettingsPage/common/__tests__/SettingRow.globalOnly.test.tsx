import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import { SettingRow } from '../SettingRow';

describe('SettingRow — a setting that exists globally only', () => {
  it('says why in a short note when the note is asked for (the project tab is open)', () => {
    render(<SettingRow label="Terminal" globalOnlyNote><input aria-label="terminal" /></SettingRow>);
    expect(screen.getByTestId('global-only-note')).toHaveTextContent(
      'Applies to all projects: a project cannot choose a program for AI Bridge to run.',
    );
    // It stays editable: the edit goes to the global value.
    expect(screen.getByLabelText('terminal')).toBeEnabled();
  });

  it('says nothing on the global tab, or for an ordinary row', () => {
    const { rerender } = render(<SettingRow label="Terminal"><input aria-label="terminal" /></SettingRow>);
    expect(screen.queryByTestId('global-only-note')).not.toBeInTheDocument();
    rerender(<SettingRow label="Terminal" globalOnlyNote={false}><input aria-label="terminal" /></SettingRow>);
    expect(screen.queryByTestId('global-only-note')).not.toBeInTheDocument();
  });
});
