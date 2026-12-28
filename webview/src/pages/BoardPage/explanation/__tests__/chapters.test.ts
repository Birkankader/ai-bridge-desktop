import { beforeEach, describe, expect, it } from 'vitest';
import type { BitbucketExplanationView } from '@/shared';
import {
  chaptersOf,
  forgetProgress,
  minutesOf,
  placeOf,
  pullRequestNamed,
  questionsAt,
  readProgress,
  refOfKey,
  shuffledOptions,
  writeProgress,
} from '../chapters';
import { DONE, EXPLANATION, WRITING } from './sample';

const states = (view: BitbucketExplanationView) => chaptersOf(view).map(chapter => [chapter.id, chapter.state]);

describe('the chapters of an explanation', () => {
  it('are its parts in reading order, with a chapter for each flow', () => {
    expect(states(DONE)).toEqual([
      ['overview', 'ready'],
      ['concepts', 'ready'],
      ['flow:A picture is uploaded', 'ready'],
      ['flow:A picture cannot be read', 'ready'],
      ['decisions', 'ready'],
      ['quiz', 'ready'],
    ]);
  });

  it('say what is being written and what comes later', () => {
    expect(states(WRITING)).toEqual([
      ['overview', 'ready'],
      ['concepts', 'ready'],
      ['flow:A picture is uploaded', 'ready'],
      ['flow:A picture cannot be read', 'writing'],
      ['decisions', 'waiting'],
      ['quiz', 'waiting'],
    ]);
  });

  it('are none before the overview is there, and leave out what is empty', () => {
    expect(chaptersOf({ key: 'ACME/files/7', state: 'explaining', explanation: null })).toEqual([]);
    const { overview } = EXPLANATION.parts;
    const plain: BitbucketExplanationView = {
      ...DONE,
      explanation: { ...EXPLANATION, parts: { overview: { ...overview!, flows: [] }, concepts: { concepts: [] }, flows: { flows: [] }, decisions: {}, quiz: { questions: [] } } },
    };
    expect(states(plain)).toEqual([['overview', 'ready']]);
  });

  it('name a part that is missing, and only the flows that are', () => {
    const { overview, flows } = EXPLANATION.parts;
    const partly: BitbucketExplanationView = {
      ...DONE,
      explanation: { ...EXPLANATION, parts: { overview, flows: { flows: flows!.flows.slice(0, 1) } }, missing: { flows: 'stopped', quiz: 'No answer.' } },
    };
    expect(chaptersOf(partly).filter(chapter => chapter.state === 'missing').map(chapter => [chapter.id, chapter.reason])).toEqual([
      ['flow:A picture cannot be read', 'stopped'],
      ['quiz', 'No answer.'],
    ]);
  });

  it('say how long they take: code by the line, not by its words', () => {
    expect(minutesOf('word '.repeat(570))).toBe(3);
    expect(minutesOf('short')).toBe(1);
    const lines = Array.from({ length: 80 }, (_, n) => ({ n, text: 'a b c d e f g h i j k l' }));
    expect(minutesOf({ path: 'a.py', side: 'new', from: 0, to: 79, lines })).toBe(2);
  });
});

describe('a question on a chapter', () => {
  it('stays with the chapter and the step it was asked at', () => {
    const chapters = chaptersOf(DONE);
    const flow = chapters[2];
    expect(placeOf(flow, { number: 3, title: 'The picture is resized' })).toBe(EXPLANATION.questions![0].place);
    expect(questionsAt(EXPLANATION, flow, chapters).map(each => each.id)).toEqual(['q1']);
    expect(questionsAt(EXPLANATION, chapters[0], chapters)).toEqual([]);
  });

  it('is shown with the overview when its chapter is gone', () => {
    const chapters = chaptersOf(DONE).filter(chapter => chapter.part !== 'flows');
    expect(questionsAt(EXPLANATION, chapters[0], chapters).map(each => each.id)).toEqual(['q1']);
  });
});

describe('the options of a question', () => {
  it('keep one order on every visit, and the right one is not always first', () => {
    const options = [{ text: 'right', right: true }, { text: 'wrong a', right: false }, { text: 'wrong b', right: false }, { text: 'wrong c', right: false }];
    const firsts = new Set<number>();
    for (let index = 0; index < 40; index += 1) {
      const question = { question: `Question ${index}`, options };
      const order = shuffledOptions(question);
      expect(order).toEqual(shuffledOptions(question));
      expect(order.map(option => option.index).sort()).toEqual([0, 1, 2, 3]);
      firsts.add(order.findIndex(option => option.right));
    }
    expect(firsts).toEqual(new Set([0, 1, 2, 3]));
  });
});

describe('what the reader has done', () => {
  beforeEach(() => localStorage.clear());

  it('is kept by pull request and forgotten for a new explanation', () => {
    writeProgress('ACME/files/7', { read: ['overview'], answers: { q: { picked: 1 } }, steps: {}, at: 0 });
    expect(readProgress('ACME/files/7')).toMatchObject({ read: ['overview'], answers: { q: { picked: 1 } } });
    expect(readProgress('ACME/files/8').read).toEqual([]);
    forgetProgress('ACME/files/7');
    expect(readProgress('ACME/files/7').read).toEqual([]);
  });

  it('starts anew when the store holds something else', () => {
    localStorage.setItem('aibridge:explanationProgress', '[1]');
    expect(readProgress('ACME/files/7')).toEqual({ read: [], answers: {}, steps: {}, at: 0 });
    localStorage.setItem('aibridge:explanationProgress', '{');
    expect(readProgress('ACME/files/7').read).toEqual([]);
  });
});

describe('a pull request named in the search', () => {
  const server = 'https://bitbucket.example.com/base';
  it('is read from its address on the connected server', () => {
    expect(pullRequestNamed(' https://bitbucket.example.com/base/projects/ACME/repos/files/pull-requests/12/overview?commentId=3 ', server)).toEqual({ projectKey: 'ACME', slug: 'files', id: 12 });
    expect(pullRequestNamed('https://bitbucket.example.com/users/deniz/repos/files/pull-requests/3', server)).toEqual({ projectKey: '~deniz', slug: 'files', id: 3 });
    expect(pullRequestNamed('https://elsewhere.example.org/projects/ACME/repos/files/pull-requests/12', server)).toBeNull();
    expect(pullRequestNamed('https://bitbucket.example.com/projects/ACME/repos/files', server)).toBeNull();
  });

  it('is read from its short name, and words are left to the search', () => {
    expect(pullRequestNamed('ACME/files#12', null)).toEqual({ projectKey: 'ACME', slug: 'files', id: 12 });
    expect(pullRequestNamed('ACME/files #12', null)).toEqual({ projectKey: 'ACME', slug: 'files', id: 12 });
    expect(refOfKey('ACME/files/12')).toEqual({ projectKey: 'ACME', slug: 'files', id: 12 });
    for (const words of ['', '#12', 'files', 'feature/thumbnails', 'ACME/files#0', 'fix the 12']) expect(pullRequestNamed(words, null)).toBeNull();
  });
});
