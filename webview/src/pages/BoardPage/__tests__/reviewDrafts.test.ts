import { beforeEach, describe, expect, it } from 'vitest';
import type { BitbucketReviewDraft, BitbucketReviewRecord } from '@/shared';
import { currentReview, discardDraft, editDraft, keepTyped, moveDraft, resetReviews, seedReview, setReview, updateDraft } from '../reviewDrafts';

const ref = { projectKey: 'PRJ', slug: 'app', id: 7 };
const record = (reviewedAt: string, drafts: BitbucketReviewDraft[], patch: Partial<BitbucketReviewRecord> = {}): BitbucketReviewRecord => ({
  source: 'agent', summary: 'S', commit: `commit-${reviewedAt}`, reviewedAt, drafts, ...patch,
});
const after = (reviewedAt: string) => ({ previous: { reviewedAt, kept: 1, gone: 0, new: 0 } });
const on = (line: number) => ({ path: 'src/a.rs', line, lineType: 'ADDED' as const, fileType: 'TO' as const });
const drafts = () => currentReview(ref)!.drafts;
const named = (text: string) => drafts().find(draft => draft.text === text)!;

beforeEach(() => resetReviews());

describe('a newer review in place of the one the window has', () => {
  it('keeps the words the user gave a finding both reviews have, on the line it has now', () => {
    seedReview(ref, record('1', [{ id: 1, text: 'can fail', severity: 'bug', anchor: on(5) }, { id: 2, text: 'slow', severity: 'risk' }]));
    editDraft(ref, named('can fail'), 'Bu satır hata verebilir.');
    updateDraft(ref, named('Bu satır hata verebilir.').id, { selected: true });
    updateDraft(ref, named('slow').id, { selected: true });
    const { id } = named('Bu satır hata verebilir.');
    // The finding comes back under another number and in other words; the other one in other words too.
    seedReview(ref, record('2', [
      { id: 1, text: 'takes long for many rows', severity: 'risk', earlier: 2 },
      { id: 2, text: 'fails on an empty list', severity: 'bug', anchor: on(9), code: 'save_all();', earlier: 1 },
    ], after('1')));
    const mine = named('Bu satır hata verebilir.');
    expect(mine).toMatchObject({ id, draftId: 2, anchor: on(9), code: 'save_all();', edited: true, original: 'fails on an empty list', selected: true });
    expect(mine.leftover).toBeUndefined();
    // The reviewer's new words were not the ones that were ticked: they are read before they are posted.
    expect(named('takes long for many rows').selected).toBe(false);
    expect(drafts()).toHaveLength(2);
  });

  it('never drops an edited draft: one whose finding is gone stays, unticked, with the commit it is of', () => {
    seedReview(ref, record('1', [{ id: 1, text: 'can fail', anchor: on(5), code: 'save_all();' }, { id: 2, text: 'rename' }, { id: 3, text: 'said before', posted: true }]));
    editDraft(ref, named('can fail'), 'mine');
    updateDraft(ref, named('mine').id, { selected: true });
    setReview(ref, record('2', [{ id: 1, text: 'something new' }], { previous: { reviewedAt: '1', kept: 0, gone: 3, new: 1 } }));
    // The draft nobody touched went with its review.
    expect(drafts().map(draft => draft.text)).toEqual(['something new', 'mine']);
    const left = named('mine');
    expect(left).toMatchObject({ leftover: true, selected: false, commit: 'commit-1', anchor: on(5), code: 'save_all();' });
    // It is not a draft of the saved review, so nothing the user does to it is told to the core as one.
    expect(left.draftId).toBeUndefined();
    // It stays through the next review as well, still of the commit it was written at.
    setReview(ref, record('3', [], after('2')));
    expect(drafts().map(draft => [draft.text, draft.commit])).toEqual([['mine', 'commit-1']]);
    // And it is a finding of the review again once the reviewer finds it again.
    setReview(ref, record('4', [{ id: 1, text: 'can  fail', anchor: on(6) }], after('3')));
    expect(drafts()).toHaveLength(1);
    expect(named('mine')).toMatchObject({ draftId: 1, anchor: on(6), edited: true });
    expect(named('mine').leftover).toBeUndefined();
    expect(named('mine').commit).toBeUndefined();
  });

  it('takes the mark of a finding not checked again off a draft that is only kept for its words', () => {
    seedReview(ref, record('1', [{ id: 1, text: 'can fail', anchor: on(5), earlier: 2, carriedOver: true }]));
    editDraft(ref, named('can fail'), 'mine');
    setReview(ref, record('2', [], { previous: { reviewedAt: '1', kept: 0, gone: 1, new: 0 } }));
    expect(named('mine').leftover).toBe(true);
    expect(named('mine').carriedOver).toBeUndefined();
  });

  it('puts the place a finding has now at the start of the user\'s own words, not the one it had', () => {
    const place = (path: string, line?: number) => ({ path, ...(line ? { line } : {}) });
    const edited = (was: BitbucketReviewDraft, words: string, now: BitbucketReviewDraft) => {
      resetReviews();
      seedReview(ref, record('1', [was]));
      editDraft(ref, drafts()[0], words);
      seedReview(ref, record('2', [{ ...now, earlier: 1 }], after('1')));
      return drafts()[0].text;
    };
    const was = { id: 1, text: 'src/a.rs:90: can fail', anchor: { path: 'src/a.rs' }, place: place('src/a.rs', 90) };
    const lower = { id: 1, text: 'src/a.rs:97: fails', anchor: { path: 'src/a.rs' }, place: place('src/a.rs', 97) };
    const shown = { id: 1, text: 'fails', anchor: on(97) };
    expect(edited(was, 'src/a.rs:90: mine', lower)).toBe('src/a.rs:97: mine');
    // The diff shows the line now, so its anchor says it.
    expect(edited(was, 'src/a.rs:90: mine', shown)).toBe('mine');
    expect(edited(shown, 'mine', lower)).toBe('src/a.rs:97: mine');
    // The user took the place out: it stays out.
    expect(edited(was, 'mine', lower)).toBe('mine');
  });

  it('says where a draft that was not posted can go, and leaves what changed on its row meanwhile', () => {
    const was = { id: 1, text: 'src/a.rs:90: can fail', anchor: { path: 'src/a.rs' }, place: { path: 'src/a.rs', line: 90 } };
    const start = () => { resetReviews(); seedReview(ref, record('1', [was])); return drafts()[0]; };
    const file = { anchor: { path: 'src/a.rs' }, text: 'can fail' };
    let sent = start();
    moveDraft(ref, sent, '1', file);
    expect(drafts()[0]).toMatchObject({ anchor: { path: 'src/a.rs' }, text: 'can fail', moved: 'file' });
    expect(drafts()[0].place).toBeUndefined();
    // The user wrote into the row while it was being sent.
    sent = start();
    editDraft(ref, sent, 'src/a.rs:90: mine');
    moveDraft(ref, sent, '1', { place: { path: 'src/a.rs', line: 90 }, text: 'src/a.rs:90: can fail' });
    expect(drafts()[0]).toMatchObject({ text: 'src/a.rs:90: mine', moved: 'pullRequest', edited: true });
    expect(drafts()[0].anchor).toBeUndefined();
    // A newer review came: it knows the line.
    sent = start();
    seedReview(ref, record('2', [{ id: 1, text: 'can fail', anchor: on(97), earlier: 1 }], after('1')));
    moveDraft(ref, sent, '1', file);
    expect(drafts()[0]).toMatchObject({ anchor: on(97), text: 'can fail' });
    expect(drafts()[0].moved).toBeUndefined();
    // It does not have the finding, and the row is there only for the user's words.
    sent = start();
    editDraft(ref, sent, 'src/a.rs:90: mine');
    sent = drafts()[0];
    seedReview(ref, record('2', [], after('1')));
    moveDraft(ref, sent, '1', { ...file, text: 'mine' });
    expect(drafts()[0]).toMatchObject({ text: 'mine', moved: 'file', leftover: true });
  });

  it('counts what is still being typed as the user\'s, and forgets it once they cancel', () => {
    seedReview(ref, record('1', [{ id: 1, text: 'one' }, { id: 2, text: 'two' }]));
    keepTyped(named('one').id, 'half a sentence');
    keepTyped(named('two').id, 'also');
    keepTyped(named('two').id, null);
    seedReview(ref, record('2', [], after('1')));
    expect(drafts().map(draft => draft.text)).toEqual(['one']);
  });

  it('goes by the words when it missed the review in between, and never by a number of another review', () => {
    seedReview(ref, record('1', [{ id: 1, text: 'can fail', anchor: on(5) }, { id: 2, text: 'rename', anchor: on(7) }]));
    editDraft(ref, named('rename'), 'mine');
    // Review 3 replaced review 2, which this window never had: its number 1 was another finding.
    seedReview(ref, record('3', [{ id: 1, text: 'something else', anchor: on(1), earlier: 2 }, { id: 2, text: 'rename', anchor: on(8) }], after('2')));
    expect(named('mine')).toMatchObject({ draftId: 2, anchor: on(8) });
    expect(named('something else').edited).toBeUndefined();
    expect(drafts()).toHaveLength(2);
  });

  it('leaves out what the user discarded and what they never changed', () => {
    seedReview(ref, record('1', [{ id: 1, text: 'one' }, { id: 2, text: 'two' }]));
    editDraft(ref, named('one'), 'mine');
    discardDraft(ref, named('mine').id);
    expect(seedReview(ref, record('2', [{ id: 1, text: 'new' }], after('1')))).toEqual({ draftIds: [1], reviewedAt: '1' });
    expect(drafts().map(draft => draft.text)).toEqual(['new']);
  });

  it('leaves out a finding the user discarded while the newer review ran, though that one carried it over', () => {
    const carried = [{ id: 1, text: 'one', earlier: 2, carriedOver: true }, { id: 2, text: 'two', earlier: 1 }];
    for (const take of [seedReview, setReview]) {
      resetReviews();
      seedReview(ref, record('1', [{ id: 1, text: 'two' }, { id: 2, text: 'one' }]));
      discardDraft(ref, named('one').id);
      expect(take(ref, record('2', carried, after('1')))).toEqual({ draftIds: [2], reviewedAt: '1' });
      expect(drafts().map(draft => draft.text)).toEqual(['two']);
    }
    // Of a review this window never had the numbers say nothing.
    resetReviews();
    seedReview(ref, record('1', [{ id: 1, text: 'two' }, { id: 2, text: 'one' }]));
    discardDraft(ref, named('one').id);
    seedReview(ref, record('3', carried, after('2')));
    expect(drafts()).toHaveLength(2);
  });

  it('knows what it posted while the newer review was being saved, though the saved one does not say so', () => {
    seedReview(ref, record('1', [{ id: 1, text: 'one' }, { id: 2, text: 'two' }]));
    updateDraft(ref, named('one').id, { posted: true, selected: true });
    seedReview(ref, record('2', [{ id: 1, text: 'one, in other words', earlier: 1 }, { id: 2, text: 'two', earlier: 2 }], after('1')));
    expect(named('one, in other words')).toMatchObject({ posted: true, selected: false });
    expect(named('two').posted).toBe(false);
  });

  it('does not tick a finding somebody said meanwhile, though the user had ticked their own words for it', () => {
    seedReview(ref, record('1', [{ id: 1, text: 'one' }]));
    editDraft(ref, named('one'), 'mine');
    updateDraft(ref, named('mine').id, { selected: true });
    seedReview(ref, record('2', [{ id: 1, text: 'one', earlier: 1, said: { commentId: 9 } }], after('1')));
    expect(named('mine')).toMatchObject({ selected: false, said: { commentId: 9 } });
  });
});
