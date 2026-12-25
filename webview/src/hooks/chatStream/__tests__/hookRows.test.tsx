import { afterEach, describe, expect, it } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { projectNativeEvent } from '../nativeProjection';
import { i18n } from '@/i18n';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import { SystemMessageRenderer } from '@/pages/ChatPage/message-renderers/SystemMessageRenderer';
import { Route } from '@/router';
import { OPEN_SETTINGS_EVENT } from '@/utils/openSettingsAt';

const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'session', runId: 'run', seq,
  timestamp: '2026-10-29T00:00:00.000Z', event,
});

const blocked = (seq: number, overrides: Partial<Extract<EngineEvent, { type: 'hook_run' }>> = {}) =>
  frame(seq, {
    type: 'hook_run', hookEvent: 'PreToolUse', command: 'node ~/check.mjs', matcher: 'run_command',
    decision: 'block', reason: 'Do not run that.', exitCode: 2, durationMs: 12, timedOut: false,
    ...overrides,
  });

describe('hook rows in the transcript', () => {
  it('shows one compact row for a block and keeps the command behind it', () => {
    const messages = projectNativeEvent([], blocked(1));
    const row = messages.find(message => message.nativeHook !== undefined);
    expect(row?.nativeHook?.hookEvent).toBe('PreToolUse');
    render(<SystemMessageRenderer message={row!} />);
    expect(screen.getByText(i18n.t('chat:native.hook.blocked', {
      event: 'PreToolUse', reason: 'Do not run that.',
    }))).toBeInTheDocument();
    // The exact command is not on screen until the row is opened.
    expect(screen.queryByText('node ~/check.mjs')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button'));
    expect(screen.getByText('node ~/check.mjs')).toBeInTheDocument();
    expect(screen.getByText(i18n.t('chat:native.hook.exitCode', { code: 2 }))).toBeInTheDocument();
  });

  it('stays quiet for a hook that succeeded and had nothing to say', () => {
    const messages = projectNativeEvent([], blocked(1, { decision: 'pass', reason: null, exitCode: 0 }));
    expect(messages.some(message => message.nativeHook !== undefined)).toBe(false);
  });

  it('shows an added-context row and a warning row', () => {
    let messages = projectNativeEvent([], blocked(1, {
      decision: 'pass', reason: null, exitCode: 0, context: true,
    }));
    messages = projectNativeEvent(messages, blocked(2, {
      decision: 'error', reason: null, exitCode: null, timedOut: true, toolCallId: null,
    }));
    const rows = messages.filter(message => message.nativeHook !== undefined);
    expect(rows).toHaveLength(2);
    expect(rows[0].nativeHook?.context).toBe(true);
    expect(rows[1].nativeHook?.timedOut).toBe(true);
  });

  it('keeps a broken-file notice out of the chat and in the journal', () => {
    const notice = frame(1, { type: 'hook_notice', message: 'The hooks file is not valid JSON.' });
    const messages = projectNativeEvent([], notice);
    expect(messages.filter(message => !message.nativeEvents)).toEqual([]);
    expect(messages.flatMap(message => message.nativeEvents ?? [])).toEqual([notice]);
  });

  it('words a block by the event it happened on', () => {
    const feedback = projectNativeEvent([], blocked(1, {
      hookEvent: 'PostToolUse', reason: 'Use a smaller file.',
    })).find(message => message.nativeHook !== undefined)!;
    render(<SystemMessageRenderer message={feedback} />);
    expect(screen.getByText(i18n.t('chat:native.hook.feedback', { reason: 'Use a smaller file.' })))
      .toBeInTheDocument();
    // The tool already ran, so "blocked this" would be false.
    expect(screen.queryByText(i18n.t('chat:native.hook.blocked', { reason: 'Use a smaller file.' })))
      .not.toBeInTheDocument();
  });

  it('words a Stop block as a request to continue and a SessionStart block as ignored', () => {
    const stop = projectNativeEvent([], blocked(1, {
      hookEvent: 'Stop', reason: 'Not finished yet.',
    })).find(message => message.nativeHook !== undefined)!;
    render(<SystemMessageRenderer message={stop} />);
    expect(screen.getByText(i18n.t('chat:native.hook.continue', { reason: 'Not finished yet.' })))
      .toBeInTheDocument();

    const session = projectNativeEvent([], blocked(2, {
      hookEvent: 'SessionStart',
      warning: 'A SessionStart hook cannot block; its result was ignored.',
    })).find(message => message.nativeHook !== undefined)!;
    render(<SystemMessageRenderer message={session} />);
    expect(screen.getByText('A SessionStart hook cannot block; its result was ignored.'))
      .toBeInTheDocument();
    // The warning is the row; it is not repeated underneath it.
    expect(screen.getAllByText('A SessionStart hook cannot block; its result was ignored.'))
      .toHaveLength(1);
  });

  it('shows a systemMessage a hook wrote and does not treat it as quiet', () => {
    const messages = projectNativeEvent([], blocked(1, {
      decision: 'pass', reason: null, exitCode: 0, systemMessage: 'Guard: checked the branch.',
    }));
    const row = messages.find(message => message.nativeHook !== undefined);
    expect(row?.nativeHook?.systemMessage).toBe('Guard: checked the branch.');
    render(<SystemMessageRenderer message={row!} />);
    expect(screen.getByText('Guard: checked the branch.')).toBeInTheDocument();
  });

  it('draws a hook the user stopped as one sentence, never as a failure', () => {
    const stopped = projectNativeEvent([], blocked(1, {
      decision: 'cancelled', reason: null, exitCode: null, timedOut: false,
    })).find(message => message.nativeHook !== undefined)!;
    const view = render(<SystemMessageRenderer message={stopped} />);
    expect(screen.getByText(i18n.t('chat:native.hook.cancelled'))).toBeInTheDocument();
    expect(screen.queryByText(/A hook failed/)).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('chat:native.hook.noReason'))).not.toBeInTheDocument();
    // One line: nothing under it repeats the stop as a problem.
    expect(view.container.querySelectorAll('p')).toHaveLength(0);
  });

  it('reads a cancelled row recorded before the core had that decision from its text', () => {
    const legacy = projectNativeEvent([], blocked(1, {
      decision: 'error', reason: null, exitCode: null,
      warning: 'The hook was stopped because the turn was cancelled.',
    })).find(message => message.nativeHook !== undefined)!;
    const view = render(<SystemMessageRenderer message={legacy} />);
    expect(screen.getByText(i18n.t('chat:native.hook.cancelled'))).toBeInTheDocument();
    expect(view.container.querySelectorAll('p')).toHaveLength(0);
  });

  it('says a failed hook once, with its exit code and what it wrote', () => {
    const failed = projectNativeEvent([], blocked(1, {
      decision: 'error', reason: null, exitCode: 1, stderrSummary: 'guard crashed',
      warning: 'The hook exited with code 1. guard crashed',
    })).find(message => message.nativeHook !== undefined)!;
    const view = render(<SystemMessageRenderer message={failed} />);
    expect(screen.getByText(i18n.t('chat:native.hook.warning', {
      event: 'PreToolUse', reason: 'The hook exited with code 1. guard crashed',
    }))).toBeInTheDocument();
    // The same words are not printed again underneath.
    expect(view.container.querySelectorAll('p')).toHaveLength(0);
  });

  it('says a timed-out hook once, the same way', () => {
    const timedOut = projectNativeEvent([], blocked(1, {
      decision: 'error', reason: null, exitCode: null, timedOut: true,
      warning: 'The hook timed out after 1 seconds and was stopped.',
    })).find(message => message.nativeHook !== undefined)!;
    const view = render(<SystemMessageRenderer message={timedOut} />);
    expect(screen.getByText(i18n.t('chat:native.hook.warning', {
      event: 'PreToolUse', reason: 'The hook timed out after 1 seconds and was stopped.',
    }))).toBeInTheDocument();
    expect(view.container.querySelectorAll('p')).toHaveLength(0);
  });

  it('keeps the ignored-field note under a row that is not a problem', () => {
    const note = '`continue: false` is ignored; use a blocking decision instead.';
    const row = projectNativeEvent([], blocked(1, {
      decision: 'pass', reason: null, exitCode: 0, warning: note,
    })).find(message => message.nativeHook !== undefined)!;
    render(<SystemMessageRenderer message={row} />);
    expect(screen.getByText(note)).toBeInTheDocument();
  });

  it('names the event that added context', () => {
    const row = projectNativeEvent([], blocked(1, {
      hookEvent: 'SessionStart', decision: 'pass', reason: null, exitCode: 0, context: true,
    })).find(message => message.nativeHook !== undefined)!;
    render(<SystemMessageRenderer message={row} />);
    expect(screen.getByText('A SessionStart hook added context.')).toBeInTheDocument();
  });
});

describe('a row of one of the app\'s own checks', () => {
  afterEach(() => i18n.changeLanguage('en'));

  const reason = 'This command cannot be undone: `git reset --hard`. AI Bridge asks before it runs.';
  const check = (overrides: Partial<Extract<EngineEvent, { type: 'hook_run' }>> = {}) =>
    projectNativeEvent([], blocked(1, {
      command: 'ai-bridge:irreversible-commands', appHook: 'irreversible-commands', decision: 'ask', exitCode: null, reason,
      ...overrides,
    })).find(message => message.nativeHook !== undefined)!;

  it('names the check in the reader\'s language and leaves the English sentence to the model', async () => {
    await i18n.changeLanguage('tr');
    render(<SystemMessageRenderer message={check()} />);
    expect(screen.getByText('AI Bridge denetimi: Geri alınamayan komutlardan önce sor')).toBeInTheDocument();
    expect(screen.queryByText(/cannot be undone/)).not.toBeInTheDocument();
    expect(screen.queryByText(/ai-bridge:/)).not.toBeInTheDocument();
  });

  it('leads to the switches of the checks', () => {
    const opened: unknown[] = [];
    const listen = (event: Event) => { opened.push((event as CustomEvent).detail); };
    window.addEventListener(OPEN_SETTINGS_EVENT, listen);
    render(<SystemMessageRenderer message={check({ appHook: 'lock-files', decision: 'deny' })} />);
    expect(screen.getByText('AI Bridge check: Keep lock files to the package manager')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Go to setting' }));
    window.removeEventListener(OPEN_SETTINGS_EVENT, listen);
    expect(opened).toEqual([{ route: Route.SETTINGS_PERMISSIONS, settingId: 'app-checks' }]);
  });

  it('shows the recorded sentence of a check this window has no name for', () => {
    render(<SystemMessageRenderer message={check({ appHook: 'from-a-newer-version', decision: 'deny' })} />);
    expect(screen.getByText(i18n.t('chat:native.hook.blocked', { reason }))).toBeInTheDocument();
  });
});
