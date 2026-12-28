import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { BitbucketMergeCheck, BitbucketPullRequest, BitbucketReviewRecord, BitbucketReviewView } from '@/shared';
import { MergeReadiness } from '../MergeReadiness';
import { ScoreRing } from '../ReviewMarks';

const pullRequest: BitbucketPullRequest = {
  id: 7, title: 'T', state: 'OPEN',
  fromRef: { id: 'refs/heads/x', displayId: 'x', latestCommit: 'abcdef123' },
  toRef: { id: 'refs/heads/main', displayId: 'main' },
  reviewers: [],
};
const clean: BitbucketMergeCheck = { canMerge: true, conflicted: false, vetoes: [] };
const view = (review: Partial<BitbucketReviewRecord> = {}): BitbucketReviewView => ({
  key: 'PRJ/app/7', state: 'done',
  review: {
    source: 'model', summary: 'S', score: 70, verdict: 'changes', commit: 'abcdef123',
    counts: { bug: 0, risk: 1, nit: 2 }, drafts: [], ...review,
  },
});

afterEach(cleanup);

describe('the agent gate detail', () => {
  it('says a review of the diff alone is partial, and offers the branch review only when given', () => {
    const onReviewBranch = vi.fn();
    const { rerender } = render(<MergeReadiness pullRequest={pullRequest} merge={clean} review={view()} language="en" />);
    expect(document.querySelector('[data-detail-caveat="partial"]')).toBeTruthy();
    expect(document.querySelector('[data-review-branch]')).toBeNull();

    rerender(<MergeReadiness pullRequest={pullRequest} merge={clean} review={view()} language="en" onReviewBranch={onReviewBranch} />);
    const button = document.querySelector<HTMLButtonElement>('[data-review-branch]')!;
    expect(button).toBeTruthy();
    fireEvent.click(button);
    expect(onReviewBranch).toHaveBeenCalledOnce();
  });

  it('shows the unused count chip only when there is unused code', () => {
    const { rerender } = render(<MergeReadiness pullRequest={pullRequest} merge={clean} review={view({ counts: { bug: 0, risk: 1, nit: 2, unused: 2 } })} language="en" />);
    const chip = document.querySelector<HTMLElement>('[data-count="unused"]')!;
    expect(chip).toBeTruthy();
    expect(chip.getAttribute('data-tone')).toBe('pending');
    expect(chip.textContent).toBe('Unused code: 2');

    rerender(<MergeReadiness pullRequest={pullRequest} merge={clean} review={view({ counts: { bug: 0, risk: 1, nit: 2, unused: 0 } })} language="en" />);
    expect(document.querySelector('[data-count="unused"]')).toBeNull();

    rerender(<MergeReadiness pullRequest={pullRequest} merge={clean} review={view({ counts: { bug: 0, risk: 1, nit: 2 } })} language="en" />);
    expect(document.querySelector('[data-count="unused"]')).toBeNull();
  });
});

describe('the score ring', () => {
  it('marks a review of the diff alone', () => {
    const { rerender } = render(<ScoreRing score={70} tone="caution" partial />);
    expect(document.querySelector('[data-partial]')).toBeTruthy();

    rerender(<ScoreRing score={70} tone="caution" />);
    expect(document.querySelector('[data-partial]')).toBeNull();
  });

  it('shows a partial review label on the large ring', () => {
    render(<MergeReadiness pullRequest={pullRequest} merge={clean} review={view()} language="en" />);
    expect(screen.getByRole('img', { name: 'The model scores this 70 out of 100 (from the diff alone)' })).toBeTruthy();
  });
});
