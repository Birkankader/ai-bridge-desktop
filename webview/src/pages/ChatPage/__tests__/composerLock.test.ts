import { describe, expect, it } from 'vitest';
import { SessionState } from '@/types';
import { ApiRecoveryStoppedError } from '@/hooks/apiRecoveryStoppedError';
import { isComposerLocked } from '../ChatInput/composerLock';

describe('isComposerLocked', () => {
  it('stays open after errors that leave the conversation usable', () => {
    expect(isComposerLocked(SessionState.Error, new ApiRecoveryStoppedError('stopped', 'network'), '/p')).toBe(false);
    expect(isComposerLocked(SessionState.Error, new Error('Service error: CLI_EXIT_ERROR - killed'), '/p')).toBe(false);
    expect(isComposerLocked(SessionState.Error, null, '/p')).toBe(false);
    expect(isComposerLocked(SessionState.Idle, null, '/p')).toBe(false);
  });

  it('locks for a session another backend owns, and without a project', () => {
    const conflict = new Error('Service error: CLI_EXIT_ERROR - Session ID abc is already in use.');
    expect(isComposerLocked(SessionState.Error, conflict, '/p')).toBe(true);
    expect(isComposerLocked(SessionState.Idle, null, null)).toBe(true);
  });
});
