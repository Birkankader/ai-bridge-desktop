import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { shownRun, suggested, PASSED_SHOWN_MS } from '../../SessionHeader/projectCommands';
import { isPanelOpen, resetPanelLayout } from '../panelState';
import {
  MAX_LOG, activeTerminalOf, closeTerminal, isOpening, noticeRuns, openTerminal, registerTerminal, resetTerminals,
  runCommand, takeTerminalOutput, terminalErrorOf, terminalState, terminalsOf,
} from '../terminalStore';

let count = 0;
const send = vi.fn(async (type: string): Promise<unknown> => (
  type === MessageType.TERMINAL_OPEN ? { status: 'ok', terminal: { id: `t${(count += 1)}`, title: 'app' } } : { status: 'ok' }
));
const sender = send as unknown as Parameters<typeof openTerminal>[0];
const test = { name: 'Test', command: 'npm run test', test: true };
const of = (dir: string) => terminalsOf(terminalState(), dir).map((tab) => tab.id);

beforeEach(() => {
  count = 0;
  send.mockClear();
  resetTerminals();
  resetPanelLayout();
});

describe('the terminals of a window', () => {
  it('belong to the folder they were opened in and go on behind another', async () => {
    await openTerminal(sender, 'D:\\one', 'failed');
    await openTerminal(sender, 'D:\\two', 'failed');
    expect(of('D:/one')).toEqual(['t1']);
    expect(activeTerminalOf(terminalState(), 'D:\\two')).toBe('t2');
    expect(send).not.toHaveBeenCalledWith(MessageType.TERMINAL_CLOSE, expect.anything());
  });

  it('give an emulator what it missed once, and what it showed before as a replay', async () => {
    await openTerminal(sender, '/one', 'failed');
    takeTerminalOutput({ terminalId: 't1', data: 'prompt' });
    const first = vi.fn();
    registerTerminal('t1', first);
    takeTerminalOutput({ terminalId: 't1', data: '> ls' });
    expect(first.mock.calls).toEqual([['prompt', false], ['> ls', false]]);
    registerTerminal('t1', null);
    takeTerminalOutput({ terminalId: 't1', data: ' files' });
    const second = vi.fn();
    registerTerminal('t1', second);
    expect(second.mock.calls).toEqual([['prompt> ls', true], [' files', false]]);
  });

  it('keep the beginning and the newest output of a long log', async () => {
    await openTerminal(sender, '/one', 'failed');
    takeTerminalOutput({ terminalId: 't1', data: `first${'x'.repeat(MAX_LOG)}last` });
    const write = vi.fn();
    registerTerminal('t1', write);
    const text = write.mock.calls[0][0] as string;
    expect(text).toHaveLength(MAX_LOG);
    expect(text.startsWith('first') && text.endsWith('last')).toBe(true);
  });

  it('say why one did not open, in its own folder only', async () => {
    send.mockResolvedValueOnce({ status: 'error', error: 'No such folder' });
    await openTerminal(sender, '/one', 'failed');
    expect(terminalErrorOf(terminalState(), '/one')).toBe('No such folder');
    expect(terminalErrorOf(terminalState(), '/two')).toBeNull();
    await openTerminal(sender, '/one', 'failed');
    expect(terminalErrorOf(terminalState(), '/one')).toBeNull();
  });
});

describe('a command of the project', () => {
  it('opens the panel without a shell of its own, and hands the line to the core', async () => {
    const started = runCommand(sender, '/one', test, 'failed');
    expect(isPanelOpen('terminal')).toBe(true);
    expect(isOpening('/one')).toBe(true);
    await started;
    expect(send).toHaveBeenCalledWith(MessageType.TERMINAL_OPEN, expect.objectContaining({ workingDir: '/one', command: 'npm run test' }));
    expect(isOpening('/one')).toBe(false);
  });

  it('is not started twice while it runs, and replaces its ended tab after', async () => {
    await runCommand(sender, '/one', test, 'failed');
    await runCommand(sender, '/one', test, 'failed');
    expect(of('/one')).toEqual(['t1']);
    takeTerminalOutput({ terminalId: 't1', data: '', exitCode: 1 });
    await runCommand(sender, '/one', test, 'failed');
    expect(of('/one')).toEqual(['t2']);
    expect(send).toHaveBeenCalledWith(MessageType.TERMINAL_CLOSE, { terminalId: 't1' });
  });

  it('is told on the button while it runs and after it ended', async () => {
    const outcome = (later = 0) => shownRun(terminalState(), '/one', Date.now() + later)?.outcome ?? null;
    await runCommand(sender, '/one', test, 'failed');
    expect(outcome()).toBe('running');
    expect(shownRun(terminalState(), '/two', Date.now())).toBeNull();
    takeTerminalOutput({ terminalId: 't1', data: '', exitCode: 0 });
    expect(outcome()).toBe('passed');
    expect(outcome(PASSED_SHOWN_MS + 1)).toBeNull();
    await runCommand(sender, '/one', test, 'failed');
    takeTerminalOutput({ terminalId: 't2', data: '', exitCode: 2 });
    expect(outcome(PASSED_SHOWN_MS + 1)).toBe('failed');
    noticeRuns('/one');
    expect(outcome()).toBeNull();
  });

  it('that ends before its answer arrives is ended all the same', async () => {
    send.mockImplementationOnce(async () => {
      takeTerminalOutput({ terminalId: 'fast', data: 'x', exitCode: 0 });
      return { status: 'ok', terminal: { id: 'fast' } };
    });
    await runCommand(sender, '/one', test, 'failed');
    expect(terminalState().tabs[0].exitCode).toBe(0);
    closeTerminal(sender, 'fast');
    expect(terminalState().tabs).toEqual([]);
  });

  it('is suggested once: not when the user keeps the same line, nor of a kind without a name', () => {
    expect(suggested({
      commands: [{ id: '1', name: 'Mine', command: 'npm run test' }],
      found: [{ kind: 'test', command: 'npm run test' }, { kind: 'build', command: 'npm run build' }, { kind: 'later' as never, command: 'x' }],
    })).toEqual([{ kind: 'build', command: 'npm run build' }]);
  });
});
