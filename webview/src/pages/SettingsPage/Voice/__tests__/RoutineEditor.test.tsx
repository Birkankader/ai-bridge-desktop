import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { RoutineEditor } from '../RoutineEditor';

const write = (name: string, commands: string) => {
  fireEvent.change(screen.getByRole('textbox', { name: 'What you say to run it' }), { target: { value: name } });
  fireEvent.change(screen.getByRole('textbox', { name: 'Commands, one on each line' }), { target: { value: commands } });
};

describe('RoutineEditor', () => {
  it('saves one command for each line that has words', () => {
    const onSave = vi.fn();
    render(<RoutineEditor taken={[]} onSave={onSave} onCancel={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    write(' take a note ', 'open Notepad\n\n  type {text} \n');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ name: 'take a note', commands: ['open Notepad', 'type {text}'], steps: [] }));
  });

  it('keeps the id of the one it changes, and refuses a name another has', () => {
    const onSave = vi.fn();
    const routine = { id: 'r1', name: 'Morning', commands: ['open Mail'], steps: [], createdAt: '2026-12-23T00:00:00Z' };
    render(<RoutineEditor routine={routine} taken={['Evening']} onSave={onSave} onCancel={vi.fn()} />);
    write('evening', 'open Mail');
    expect(screen.getByText('Another routine has this name.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    write('Morning', 'open Calendar');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(onSave).toHaveBeenCalledWith({ ...routine, commands: ['open Calendar'] });
  });
});
