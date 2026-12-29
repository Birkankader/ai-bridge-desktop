import { describe, expect, it } from 'vitest';
import type { GitSummaryAnswer } from '@/shared';
import { nextStep } from '../nextStep';

const clean: GitSummaryAnswer = {
  status: 'ok',
  repository: true,
  root: '/repo',
  branch: 'feature',
  detached: false,
  head: 'abc',
  upstream: 'origin/feature',
  ahead: 0,
  behind: 0,
  remote: true,
  files: 0,
  unmerged: 0,
  added: 0,
  removed: 0,
  partly: false,
  base: { name: 'origin/main', ahead: 0, behind: 0 },
};
const own = { name: 'origin/main', ahead: 3, behind: 1 };

describe('the one step a branch waits for', () => {
  it('is nothing when all of it is where it belongs', () => {
    expect(nextStep(clean)).toBeNull();
    expect(nextStep({ ...clean, base: null })).toBeNull();
  });

  it('puts conflicts first, then what is not committed', () => {
    expect(nextStep({ ...clean, files: 5, unmerged: 2 })).toEqual({ kind: 'resolve', files: 2 });
    expect(nextStep({ ...clean, files: 5, ahead: 1, base: own })).toEqual({ kind: 'commit' });
  });

  it('is a push while commits are not on the remote, the first one of a branch included', () => {
    expect(nextStep({ ...clean, ahead: 2, base: own })).toEqual({ kind: 'push', commits: 2 });
    expect(nextStep({ ...clean, upstream: null, base: own })).toEqual({ kind: 'push', commits: 3 });
    // A branch just made has nothing to push, and a repository without a remote nowhere.
    expect(nextStep({ ...clean, upstream: null })).toBeNull();
    expect(nextStep({ ...clean, upstream: null, remote: false, base: own })).toBeNull();
  });

  it('is the pull request once the branch is pushed, never one of the main branch into itself', () => {
    expect(nextStep({ ...clean, base: own })).toEqual({ kind: 'pullRequest' });
    expect(nextStep({ ...clean, branch: 'main', upstream: 'fork/main', base: own })).toBeNull();
  });

  it('is only the commit on a detached head and before the first commit', () => {
    expect(nextStep({ ...clean, branch: null, detached: true, upstream: null, base: own })).toBeNull();
    expect(nextStep({ ...clean, head: null, upstream: null, base: null })).toBeNull();
    expect(nextStep({ ...clean, head: null, upstream: null, files: 1 })).toEqual({ kind: 'commit' });
  });
});
