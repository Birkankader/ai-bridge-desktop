import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/react';
import { Dialog } from '@/components/Dialog';
import { useCloseSettingsOnEscape } from '../useCloseSettingsOnEscape';

const close = vi.fn();
vi.mock('../useCloseSettings', () => ({ useCloseSettings: () => close }));

function Host({ enabled = true }: { enabled?: boolean }) {
  useCloseSettingsOnEscape(enabled);
  return <input aria-label="search" />;
}

afterEach(() => { cleanup(); close.mockClear(); });

describe('Escape leaves settings when they are a page of the shell', () => {
  it('closes them, from anywhere in the page', () => {
    render(<Host />);
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(close).toHaveBeenCalledTimes(1);
  });

  it('does nothing while it is not the shell page (the overlay is a dialog and closes itself)', () => {
    render(<Host enabled={false} />);
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(close).not.toHaveBeenCalled();
  });

  it('yields to a key that something already used, such as the search box clearing itself', () => {
    const { getByLabelText } = render(<Host />);
    const search = getByLabelText('search');
    search.addEventListener('keydown', (event) => event.preventDefault());
    fireEvent.keyDown(search, { key: 'Escape' });
    expect(close).not.toHaveBeenCalled();
  });

  it('yields to a layer open over the page (a select list, a confirmation)', () => {
    const onDialogClose = vi.fn();
    render(<><Host /><Dialog label="Confirm" onClose={onDialogClose}><button type="button">ok</button></Dialog></>);
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(onDialogClose).toHaveBeenCalledTimes(1);
    expect(close).not.toHaveBeenCalled();
  });

  it('ignores other keys and modified Escapes', () => {
    render(<Host />);
    fireEvent.keyDown(document.body, { key: 'Enter' });
    fireEvent.keyDown(document.body, { key: 'Escape', ctrlKey: true });
    expect(close).not.toHaveBeenCalled();
  });
});
