import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { EntryFrame } from '../EntryFrame';
import { PromptDock } from '../PromptDock';

afterEach(cleanup);

describe('EntryFrame', () => {
  it('draws the content with no time, and says who spoke only to assistive tech', () => {
    const { container } = render(
      <EntryFrame label="You">
        <p>hello</p>
      </EntryFrame>,
    );
    expect(screen.getByText('hello')).toBeInTheDocument();
    expect(screen.getByText('You').className).toContain('sr-only');
    expect(container.querySelector('time')).toBeNull();
  });

  it('draws no label for an entry with none', () => {
    const { container } = render(<EntryFrame><p>text</p></EntryFrame>);
    expect(container.querySelector('[data-entry]')?.children).toHaveLength(1);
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
    expect(screen.getByText('Now').className).not.toContain('sr-only');
    expect(dock).toContainElement(screen.getByText('Run this command?'));
  });
});
