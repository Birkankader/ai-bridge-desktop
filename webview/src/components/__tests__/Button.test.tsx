import { createRef } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { Button, buttonClass } from '../Button';

describe('Button', () => {
  it('is a line button of the middle size that never submits a form unless told to', () => {
    const submit = vi.fn((event: Event) => event.preventDefault());
    render(
      <form onSubmit={(event) => submit(event.nativeEvent)}>
        <Button>Cancel</Button>
        <Button variant="primary" type="submit">Save</Button>
      </form>,
    );
    const cancel = screen.getByRole('button', { name: 'Cancel' });
    expect(cancel).toHaveAttribute('type', 'button');
    expect(cancel.className).toBe('app-button app-button--line');
    expect(cancel).not.toHaveAttribute('data-size');
    fireEvent.click(cancel);
    expect(submit).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(submit).toHaveBeenCalledTimes(1);
  });

  it('draws each weight with the one class of that weight', () => {
    render(
      <>
        <Button variant="primary">P</Button>
        <Button variant="quiet">Q</Button>
        <Button variant="danger">D</Button>
      </>,
    );
    expect(screen.getByRole('button', { name: 'P' }).className).toContain('bg-accent-primary');
    expect(screen.getByRole('button', { name: 'Q' }).className).toBe('app-button app-button--quiet');
    expect(screen.getByRole('button', { name: 'D' }).className).toBe('app-button app-button--danger');
    expect(buttonClass('line')).toBe('app-button app-button--line');
  });

  it('takes its size and shape as attributes, keeps where-it-sits classes, and passes its ref and props on', () => {
    const ref = createRef<HTMLButtonElement>();
    const onClick = vi.fn();
    render(<Button ref={ref} size="lg" shape="pill" className="mt-4 w-full" disabled aria-label="Go" onClick={onClick}>Go</Button>);
    const button = screen.getByRole('button', { name: 'Go' });
    expect(ref.current).toBe(button);
    expect(button).toHaveAttribute('data-size', 'lg');
    expect(button).toHaveAttribute('data-shape', 'pill');
    expect(button.className).toBe('app-button app-button--line mt-4 w-full');
    expect(button).toBeDisabled();
  });
});
