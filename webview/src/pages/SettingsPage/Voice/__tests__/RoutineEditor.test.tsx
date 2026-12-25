import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { RoutineEditor } from '../RoutineEditor';

const write = (name: string, commands: string) => {
  fireEvent.change(screen.getByRole('textbox', { name: 'What you say to run it' }), { target: { value: name } });
  fireEvent.change(screen.getByRole('textbox', { name: 'Commands, one on each line' }), { target: { value: commands } });
};

describe('RoutineEditor', () => {
  it('saves one command for each line that has words', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    render(<RoutineEditor taken={[]} onSave={onSave} onCancel={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    write(' take a note ', 'open Notepad\n\n  type {text} \n');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ name: 'take a note', commands: ['open Notepad', 'type {text}'], steps: [] }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
  });

  it('keeps the id of the one it changes, and refuses a name another has', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    const routine = { id: 'r1', name: 'Morning', commands: ['open Mail'], steps: [], createdAt: '2026-12-23T00:00:00Z' };
    render(<RoutineEditor routine={routine} taken={['Evening']} onSave={onSave} onCancel={vi.fn()} />);
    write('evening', 'open Mail');
    expect(screen.getByText('Another routine has this name.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    write('Morning', 'open Calendar');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(onSave).toHaveBeenCalledWith({ ...routine, commands: ['open Calendar'] });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
  });

  it('keeps one id for a new routine that is saved again, and says why it was not saved', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    render(<RoutineEditor taken={[]} problem="The disk is full" onSave={onSave} onCancel={vi.fn()} />);
    expect(screen.getByRole('alert')).toHaveTextContent('The disk is full');
    write('take a note', 'open Notepad');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(2));
    expect(onSave.mock.calls[1][0].id).toBe(onSave.mock.calls[0][0].id);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
  });
});
