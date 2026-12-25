import { describe, expect, it } from 'vitest';
import { chatModels } from '../chatModels';

const listed = ['chat-a', 'embedder', 'chat-b', 'listener'];
const profile = { embeddingModel: 'embedder', transcriptionModel: 'listener' };

describe('chatModels', () => {
  it('leaves out the models the profile names for code search and speech, and keeps the order', () => {
    expect(chatModels(listed, profile)).toEqual(['chat-a', 'chat-b']);
  });

  it('keeps what is chosen, whatever it is for', () => {
    expect(chatModels(listed, profile, 'listener')).toEqual(['chat-a', 'chat-b', 'listener']);
    expect(chatModels(listed, profile, undefined, '', 'embedder')).toEqual(['chat-a', 'embedder', 'chat-b']);
  });

  it('adds nothing the list does not have', () => {
    expect(chatModels(['chat-a'], profile, 'typed-by-hand')).toEqual(['chat-a']);
  });

  it('leaves the list alone while no profile says otherwise', () => {
    expect(chatModels(listed, undefined)).toEqual(listed);
    expect(chatModels(listed, {})).toEqual(listed);
  });
});
