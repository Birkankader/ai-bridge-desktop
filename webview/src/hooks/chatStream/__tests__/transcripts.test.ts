import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { EngineEventEnvelope } from '@/shared';
import type { LoadedMessageDto } from '@/types';

const request = vi.fn<(type: string, payload: Record<string, unknown>) => Promise<unknown>>();
vi.mock('@/api/bridge/Bridge', () => ({ getBridge: () => ({ request }) }));

import {
  forgetTranscript, joinPage, keepTranscript, markAsRead, prefetchTranscript, readTranscriptPage, resetTranscripts,
  transcriptOf, type Transcript, type TranscriptPage,
} from '../transcripts';

const row = (uuid: string) => ({ uuid, type: 'user', message: { role: 'user', content: uuid } }) as unknown as LoadedMessageDto;
const rows = (...uuids: string[]) => uuids.map(row);
const transcript = (messages: LoadedMessageDto[], more: Partial<Transcript> = {}): Transcript => ({
  messages, hasMore: false, oldestUuid: null, usage: null, nativeModel: null, harness: 'claude', at: 0, ...more,
});
const page = (messages: LoadedMessageDto[], more: Partial<TranscriptPage> = {}): TranscriptPage => ({
  rows: messages, seqs: null, hasMore: false, oldestUuid: null, ...more,
});
const ids = (messages: LoadedMessageDto[]) => messages.map((message) => message.uuid);

/** Turns of three records each. */
const frame = (seq: number): EngineEventEnvelope => {
  const turn = Math.ceil(seq / 3);
  return {
    schemaVersion: 1, runtimeId: 'native', sessionId: 's', runId: `run-${turn}`, seq, timestamp: '2026-11-05T00:00:00.000Z',
    event: seq % 3 === 1 ? { type: 'turn_started', messageId: `m${turn}`, content: 'q' }
      : seq % 3 === 2 ? { type: 'assistant_message', messageId: `a${turn}`, text: 'answer' }
        : { type: 'turn_ended', status: 'completed' },
  };
};
const nativePage = (from: number, to: number) => readTranscriptPage({
  runtimeId: 'native', messages: [], hasMore: from > 1, oldestUuid: String(from),
  engineEvents: Array.from({ length: to - from + 1 }, (_, i) => frame(from + i)),
});
const seqsOf = (messages: LoadedMessageDto[]) => messages.find((message) => message.nativeEvents)?.nativeEvents?.map((event) => event.seq);

beforeEach(() => {
  resetTranscripts();
  request.mockReset();
});

describe('the kept transcripts', () => {
  it('let go of the ones used longest ago, never of the one just kept', () => {
    for (let i = 0; i < 20; i += 1) keepTranscript(`s${i}`, transcript(rows('a')));
    expect(transcriptOf('s0')).toBeUndefined();
    expect(transcriptOf('s4')).toBeDefined();
    keepTranscript('huge', transcript(Array.from({ length: 7000 }, (_, i) => row(String(i)))));
    expect(transcriptOf('huge')).toBeDefined();
    expect(transcriptOf('s19')).toBeUndefined();
  });

  it('forget a deleted chat', () => {
    keepTranscript('s', transcript(rows('a')));
    forgetTranscript('s');
    expect(transcriptOf('s')).toBeUndefined();
  });
});

describe('joinPage', () => {
  it('gives back the very same list when nothing was added, so nothing is drawn again', () => {
    const messages = markAsRead(rows('a', 'b', 'c', 'd'));
    const joined = joinPage('s', transcript(messages, { oldestUuid: 'a' }), page(rows('c', 'd'), { hasMore: true, oldestUuid: 'c' }));
    expect(joined.messages).toBe(messages);
    expect(joined).toMatchObject({ hasMore: false, oldestUuid: 'a' });
  });

  it('takes the page over what only streamed here, and keeps the older pages in front of it', () => {
    const streamed = rows('a', 'b', 'c', 'half');
    const joined = joinPage('s', transcript(streamed, { oldestUuid: 'a' }), page(rows('b', 'c', 'd'), { hasMore: true, oldestUuid: 'b' }));
    expect(ids(joined.messages)).toEqual(['a', 'b', 'c', 'd']);
    expect(joined).toMatchObject({ hasMore: false, oldestUuid: 'a' });
  });

  it('shows the page alone when the two do not meet, so no gap is hidden', () => {
    const joined = joinPage('s', transcript(markAsRead(rows('a', 'b'))), page(rows('x', 'y'), { hasMore: true, oldestUuid: 'x' }));
    expect(ids(joined.messages)).toEqual(['x', 'y']);
    expect(joined).toMatchObject({ hasMore: true, oldestUuid: 'x' });
  });

  it('joins a built-in chat by its records', () => {
    const before = nativePage(1, 6);
    const messages = markAsRead(before.rows);
    const kept = transcript(messages, { oldestUuid: '1', harness: 'native' });
    expect(joinPage('s', kept, nativePage(4, 6)).messages).toBe(messages);
    const grown = joinPage('s', kept, nativePage(4, 9));
    expect(seqsOf(grown.messages)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(grown.oldestUuid).toBe('1');
    const apart = joinPage('s', kept, nativePage(8, 9));
    expect(seqsOf(apart.messages)).toEqual([8, 9]);
    expect(apart).toMatchObject({ hasMore: true, oldestUuid: '8' });
  });
});

describe('prefetchTranscript', () => {
  const answer = (...uuids: string[]) => ({ messages: rows(...uuids), hasMore: false, oldestUuid: null });

  it('reads a chat once, and not again while the copy is young', async () => {
    request.mockResolvedValue(answer('a', 'b'));
    await Promise.all([prefetchTranscript('s', '/p'), prefetchTranscript('s', '/p')]);
    await prefetchTranscript('s', '/p');
    expect(request.mock.calls).toEqual([['GET_SESSION_PAGE', { sessionId: 's', workingDir: '/p' }]]);
    expect(ids(transcriptOf('s')!.messages)).toEqual(['a', 'b']);
    expect(transcriptOf('s')!.harness).toBe('claude');
  });

  it('keeps nothing of a chat that is not there, and is silent when it cannot be read', async () => {
    request.mockResolvedValueOnce({ messages: [], notFound: true });
    await prefetchTranscript('gone', '/p');
    request.mockRejectedValueOnce(new Error('unreadable'));
    await prefetchTranscript('broken', '/p');
    await prefetchTranscript('nowhere', null);
    expect([transcriptOf('gone'), transcriptOf('broken')]).toEqual([undefined, undefined]);
    expect(request).toHaveBeenCalledTimes(2);
  });

  it('gives way to what the page kept while it was on its way', async () => {
    let arrive: (value: unknown) => void = () => undefined;
    request.mockReturnValueOnce(new Promise((resolve) => { arrive = resolve; }));
    const reading = prefetchTranscript('s', '/p');
    const live = rows('a', 'b', 'c');
    keepTranscript('s', transcript(live));
    arrive(answer('a', 'b'));
    await reading;
    expect(transcriptOf('s')!.messages).toBe(live);
  });
});
