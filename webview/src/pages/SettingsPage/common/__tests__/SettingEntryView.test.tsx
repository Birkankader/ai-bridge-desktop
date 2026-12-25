import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import type { SettingEntry } from '../../catalog';
import { SettingEntryView } from '../SettingEntryView';

const entry = (id: string, component: SettingEntry['component']): SettingEntry => (
  { id, category: 'chat', kind: 'row', keywords: '', component }
);

describe('a setting on its page or among the results', () => {
  // React reports what a boundary caught, which is what this suite is about.
  beforeEach(() => { vi.spyOn(console, 'error').mockImplementation(() => {}); });
  afterEach(() => { vi.restoreAllMocks(); });

  it('that fails to draw says so in its own place, and the ones beside it go on', () => {
    let broken = true;
    const Broken = () => {
      if (broken) throw new Error('no such profile');
      return <button type="button">Repaired</button>;
    };
    render(<>
      <SettingEntryView entry={entry('broken', Broken)} />
      <SettingEntryView entry={entry('whole', () => <input aria-label="Whole" />)} />
    </>);
    expect(screen.getByText('This setting could not be shown.')).toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: 'Whole' })).toBeInTheDocument();

    broken = false;
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(screen.getByRole('button', { name: 'Repaired' })).toBeInTheDocument();
    expect(screen.queryByText('This setting could not be shown.')).toBeNull();
  });
});
