import { describe, expect, it } from 'vitest';
import { insertMention, lineParts, mentionQuery, suggestPeople, SUGGESTIONS_MAX } from '../mentions';

const PEOPLE = [
  { id: 'ayse', name: 'Ayşe Kaya' },
  { id: 'can1', name: 'Can Demir' },
  { id: 'can2', name: 'Can Ak' },
  { id: 'ireis', name: 'İrem Işık' },
];
const ids = (query: string) => suggestPeople(PEOPLE, query).map(person => person.id);

describe('mentionQuery', () => {
  it('is what is typed between an @ that starts a word and the caret', () => {
    expect(mentionQuery('@', 1)).toEqual({ at: 0, query: '' });
    expect(mentionQuery('selam @can', 10)).toEqual({ at: 6, query: 'can' });
    expect(mentionQuery('selam @can', 8)).toEqual({ at: 6, query: 'c' });
    expect(mentionQuery('@Can De', 7)).toEqual({ at: 0, query: 'Can De' });
    expect(mentionQuery('@can ', 5)).toBeNull();
    expect(mentionQuery('a@can', 5)).toBeNull();
    expect(mentionQuery('selam', 5)).toBeNull();
  });
});

describe('suggestPeople', () => {
  it('finds a name by its start, a word of it or the login, the Turkish letters included', () => {
    expect(ids('')).toEqual(['ayse', 'can1', 'can2', 'ireis']);
    expect(ids('CAN')).toEqual(['can1', 'can2']);
    expect(ids('can d')).toEqual(['can1']);
    expect(ids('ak')).toEqual(['can2']);
    expect(ids('irem')).toEqual(['ireis']);
    expect(ids('ışık')).toEqual(['ireis']);
    const many = Array.from({ length: 20 }, (_, index) => ({ id: `p${index}`, name: 'Ali' }));
    expect(suggestPeople(many, 'a')).toHaveLength(SUGGESTIONS_MAX);
  });
});

describe('insertMention', () => {
  it('puts the name in place of what was typed, with one space after it', () => {
    expect(insertMention('selam @ca', { at: 6, query: 'ca' }, 'Can Ak')).toEqual({ text: 'selam @Can Ak ', caret: 14 });
    expect(insertMention('@c nerede', { at: 0, query: 'c' }, 'Can Ak')).toEqual({ text: '@Can Ak nerede', caret: 8 });
  });
});

describe('lineParts', () => {
  it('marks the longest name after an @ and tells the user apart', () => {
    expect(lineParts('@Can Ak gel', PEOPLE, 'can1')).toEqual([{ text: '@Can Ak', tag: 'other' }, { text: ' gel' }]);
    expect(lineParts('hey @can, gel', PEOPLE, 'can1')).toEqual([{ text: 'hey ' }, { text: '@can', tag: 'me' }, { text: ', gel' }]);
    expect(lineParts('@canan', PEOPLE, 'can1')).toEqual([{ text: '@canan' }]);
    expect(lineParts('@İREM IŞIK!', PEOPLE, 'ireis')).toEqual([{ text: '@İREM IŞIK', tag: 'me' }, { text: '!' }]);
    expect(lineParts('düz yazı', PEOPLE, null)).toEqual([{ text: 'düz yazı' }]);
  });
});
