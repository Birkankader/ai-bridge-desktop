import { useState } from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { OfficeView } from '../officeTypes';
import { currentChoice, LookPanel, withChoice } from '../LookPanel';
import { lookKey, type LookChoice } from '../room/look';
import type { ShopOutcome } from '../useOffice';

// jsdom has no WebGL; the portrait is drawn by the room's own code, tested on its own.
vi.mock('../room/portrait', () => ({
  Portrait: class {
    draw() {}
    dispose() {}
  },
}));

function outcome(refused?: string): ShopOutcome {
  return { view: {} as OfficeView, refused };
}

function Panel(props: {
  saved?: LookChoice | null;
  connected?: boolean;
  keepsLooks?: boolean;
  save: (look: LookChoice | null) => Promise<ShopOutcome>;
  onDraft?: (draft: LookChoice | null) => void;
}) {
  const [draft, setDraft] = useState<LookChoice | null>(null);
  return (
    <LookPanel
      id="me"
      saved={props.saved ?? null}
      connected={props.connected ?? true}
      night={false}
      keepsLooks={props.keepsLooks ?? true}
      draft={draft}
      onDraft={next => {
        props.onDraft?.(next);
        setDraft(next);
      }}
      save={props.save}
    />
  );
}

describe('LookPanel', () => {
  it('says why the figure cannot be changed without an office server that keeps looks', () => {
    const save = vi.fn();
    const { rerender } = render(<Panel connected={false} save={save} />);
    expect(screen.getByText('Connect to an office server to change how you look.')).toBeTruthy();
    rerender(<Panel keepsLooks={false} save={save} />);
    expect(screen.getByText(/does not keep looks yet/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
  });

  it("starts from the user's own look, and saves only a change", async () => {
    const save = vi.fn().mockResolvedValue(outcome());
    const onDraft = vi.fn();
    render(<Panel save={save} onDraft={onDraft} />);
    await waitFor(() => expect(onDraft).toHaveBeenCalledWith(currentChoice('me', null)));
    const button = screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: 'Woman' }));
    fireEvent.click(screen.getByRole('button', { name: 'Ponytail' }));
    expect(screen.getByText('Only you see this until you save.')).toBeTruthy();
    expect(button.disabled).toBe(false);
    fireEvent.click(button);
    await screen.findByText('Saved. Everyone in the office sees your new look.');
    const sent = save.mock.calls[0][0] as LookChoice;
    expect(sent.body).toBe('woman');
    expect(sent.hairStyle).toBe('ponytail');
    expect(sent.beard).toBe('none');
  });

  it('offers a beard only for a man, and takes it off with another build', () => {
    render(<Panel save={vi.fn()} />);
    expect(screen.queryByRole('group', { name: 'Beard' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Man' }));
    fireEvent.click(screen.getByRole('button', { name: 'Full beard' }));
    expect(screen.getByRole('button', { name: 'Full beard' }).getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(screen.getByRole('button', { name: 'Woman' }));
    expect(screen.queryByRole('group', { name: 'Beard' })).toBeNull();
    expect(withChoice({ body: 'man', beard: 'full' }, 'body', 'woman')).toEqual({ body: 'woman', beard: 'none' });
    expect(withChoice({ body: 'man', beard: 'full' }, 'skin', '#6e4630').beard).toBe('full');
  });

  it('marks the chosen colour and names each swatch', () => {
    render(<Panel save={vi.fn()} saved={{ skin: '#9A6446' }} />);
    const skin = screen.getByRole('group', { name: 'Skin' });
    const swatch = skin.querySelector('[aria-pressed="true"]');
    expect(swatch?.getAttribute('aria-label')).toBe('Skin: colour 7');
  });

  it('goes back to the automatic look only when one was saved', async () => {
    const save = vi.fn().mockResolvedValue(outcome());
    const { unmount } = render(<Panel save={save} />);
    expect(screen.queryByRole('button', { name: /automatic look/ })).toBeNull();
    unmount();

    render(<Panel save={save} saved={{ body: 'man', beard: 'full' }} />);
    fireEvent.click(screen.getByRole('button', { name: /automatic look/ }));
    await screen.findByText('You have your automatic look again.');
    expect(save).toHaveBeenCalledWith(null);
  });

  it("says what the server refused, and keeps the draft", async () => {
    const save = vi.fn().mockResolvedValue(outcome('unknownInstall'));
    const onDraft = vi.fn();
    render(<Panel save={save} onDraft={onDraft} />);
    fireEvent.click(screen.getByRole('button', { name: 'Man' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await screen.findByText(/does not know this computer yet/);
    const last = onDraft.mock.calls[onDraft.mock.calls.length - 1][0] as LookChoice;
    expect(last.body).toBe('man');
    expect(lookKey(last)).not.toBe(lookKey(currentChoice('me', null)));
  });
});
