import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { EntryFrame } from '../EntryFrame';
import { PromptDock } from '../PromptDock';

afterEach(cleanup);

describe('EntryFrame', () => {
  it('puts the time and who spoke in a gutter beside the content', () => {
    render(
      <EntryFrame timestamp="2026-10-27T14:02:00.000Z" label="You">
        <p>hello</p>
      </EntryFrame>,
    );
    expect(screen.getByText('You')).toBeInTheDocument();
    expect(document.querySelector('time')).toHaveAttribute('dateTime', '2026-10-27T14:02:00.000Z');
    expect(screen.getByText('hello')).toBeInTheDocument();
  });

  it('keeps the gutter\'s column but leaves it empty when asked', () => {
    const { container } = render(
      <EntryFrame timestamp="2026-10-27T14:02:00.000Z" label="You" hideGutter>
        <p>hello</p>
      </EntryFrame>,
    );
    expect(screen.queryByText('You')).not.toBeInTheDocument();
    expect(container.querySelector('time')).toBeNull();
    expect(container.querySelector('[data-entry]')?.className).toContain('grid-cols-');
  });

  it('keeps the time on one line: a 12-hour clock ("12:00 PM") must not wrap in its gutter', () => {
    render(
      <EntryFrame timestamp="2026-10-27T12:00:00.000Z" label="Claude">
        <p>hello</p>
      </EntryFrame>,
    );
    expect(document.querySelector('time')?.className).toContain('whitespace-nowrap');
    // The column is wide enough for it (63px at the default 13px root).
    expect(document.querySelector('[data-entry]')?.className).toContain('grid-cols-[4.8462rem_');
  });

  it('draws no time for an entry with none', () => {
    const { container } = render(<EntryFrame label="Claude"><p>text</p></EntryFrame>);
    expect(container.querySelector('time')).toBeNull();
    expect(screen.getByText('Claude')).toBeInTheDocument();
  });
});

describe('PromptDock', () => {
  it('holds the question as the last entry, marked as waiting on the user and pinned to the bottom of the scroll area', () => {
    const { container } = render(
      <PromptDock>
        <p>Run this command?</p>
      </PromptDock>,
    );
    const dock = container.querySelector('[data-prompt-dock]');
    expect(dock).not.toBeNull();
    expect(dock?.className).toContain('sticky');
    expect(dock?.className).toContain('bottom-0');
    expect(screen.getByText('Now').className).toContain('text-state-pending-fg');
    expect(dock).toContainElement(screen.getByText('Run this command?'));
  });
});
