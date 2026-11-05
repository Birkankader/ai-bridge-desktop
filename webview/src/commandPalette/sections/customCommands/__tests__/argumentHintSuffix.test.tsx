import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { ArgumentHintSuffix } from '../ArgumentHintSuffix';

describe('ArgumentHintSuffix', () => {
  it('truncates a long hint and keeps the whole text on hover', () => {
    const hint = '[version] [channel] [notes] [ticket] [reviewer] [date]';
    render(<ArgumentHintSuffix hint={hint} />);
    const suffix = screen.getByText(hint);
    expect(suffix).toHaveClass('truncate');
    expect(suffix).toHaveClass('max-w-[14rem]');
    expect(suffix).toHaveAttribute('title', hint);
    expect(suffix).toHaveAttribute('dir', 'auto');
  });
});
