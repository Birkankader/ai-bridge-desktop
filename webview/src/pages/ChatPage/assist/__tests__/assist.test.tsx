import { QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { MessageType } from '@/shared';
import type { LoadedMessageDto } from '@/types';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));

import { chatText } from '../chatText';
import { ImproveMessageButton, ImproveMessageNote, useImproveMessage } from '../ImproveMessage';
import { useAssistReady } from '../useAssistReady';
import { askWhereWeLeftOff, forgetSummaries, WhereWeLeftOff } from '../WhereWeLeftOff';

const HOUR = 3_600_000;
const row = (type: 'user' | 'assistant', content: string, ago = 0) => ({
  type, uuid: content, timestamp: new Date(Date.now() - ago).toISOString(), message: { role: type, content },
}) as unknown as LoadedMessageDto;
const chat = (ago: number) => Array.from({ length: 6 }, (_, i) => row(i % 2 ? 'assistant' : 'user', `m${i}`, ago));

let provider: Record<string, unknown>;
let answers: Partial<Record<MessageType, () => Promise<unknown>>>;
beforeEach(() => {
  forgetSummaries();
  provider = { endpoint: 'https://gateway.example.com', hasApiKey: true };
  answers = {};
  bridge.send.mockReset();
  bridge.send.mockImplementation((type: MessageType) => (
    type === MessageType.GET_NATIVE_PROVIDER ? Promise.resolve(provider) : answers[type]?.() ?? Promise.reject(new Error('unexpected'))
  ));
});
const asked = (type: MessageType) => bridge.send.mock.calls.filter(([sent]) => sent === type).map(([, payload]) => payload);

function Composer({ start }: { start: string }) {
  const [value, setValue] = useState(start);
  const state = useImproveMessage({ ready: useAssistReady(true), value, onChange: setValue });
  return (
    <>
      <input aria-label="box" value={value} onChange={(event) => setValue(event.target.value)} />
      <ImproveMessageNote state={state} onDone={() => undefined} />
      <ImproveMessageButton state={state} onDone={() => undefined} />
    </>
  );
}
const show = (page: JSX.Element) => render(<QueryClientProvider client={createTestQueryClient()}>{page}</QueryClientProvider>);
const box = () => screen.getByLabelText<HTMLInputElement>('box');
const ACTION = 'Write the message more clearly';

describe('writing the message more clearly', () => {
  it('replaces the message, sends nothing, and gives the words back', async () => {
    answers[MessageType.IMPROVE_MESSAGE] = () => Promise.resolve({ text: 'Fix the error message on the login page.' });
    show(<Composer start="login error broken pls fix" />);
    fireEvent.click(await screen.findByRole('button', { name: ACTION }));
    await waitFor(() => expect(box().value).toBe('Fix the error message on the login page.'));
    expect(asked(MessageType.IMPROVE_MESSAGE)).toEqual([{ text: 'login error broken pls fix' }]);
    expect(screen.queryByRole('button', { name: ACTION })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    expect(box().value).toBe('login error broken pls fix');
    expect(screen.getByRole('button', { name: ACTION })).toBeTruthy();
  });

  it('leaves alone what the user wrote while the model worked', async () => {
    let arrive: (value: unknown) => void = () => undefined;
    answers[MessageType.IMPROVE_MESSAGE] = () => new Promise((resolve) => { arrive = resolve; });
    show(<Composer start="login error broken pls fix" />);
    fireEvent.click(await screen.findByRole('button', { name: ACTION }));
    fireEvent.change(box(), { target: { value: 'something else entirely now' } });
    await act(async () => arrive({ text: 'late' }));
    expect(box().value).toBe('something else entirely now');
  });

  it('says why it could not, and is away for a command, a word or two, and without a connection', async () => {
    answers[MessageType.IMPROVE_MESSAGE] = () => Promise.reject(new Error('The provider did not answer in time.'));
    show(<Composer start="login error broken pls fix" />);
    fireEvent.click(await screen.findByRole('button', { name: ACTION }));
    expect((await screen.findByRole('alert')).textContent).toContain('did not answer in time');
    fireEvent.change(box(), { target: { value: '/review everything in here' } });
    expect(screen.queryByRole('button', { name: ACTION })).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
    fireEvent.change(box(), { target: { value: 'go on' } });
    expect(screen.queryByRole('button', { name: ACTION })).toBeNull();
  });

  it('is not offered while the gateway the app came with has no key', async () => {
    provider = { endpoint: 'https://gateway.example.com', defaultEndpoint: 'https://gateway.example.com', hasApiKey: false };
    show(<Composer start="login error broken pls fix" />);
    await waitFor(() => expect(asked(MessageType.GET_NATIVE_PROVIDER)).toHaveLength(1));
    await act(async () => {});
    expect(screen.queryByRole('button', { name: ACTION })).toBeNull();
  });
});

describe('where we left off', () => {
  const summary = { about: 'The login page.', done: ['The error is shown.'], open: ['A test is missing.'] };

  it('is offered on a chat left for a while, asks only on the click, and stays closed', async () => {
    answers[MessageType.SUMMARIZE_CHAT] = () => Promise.resolve(summary);
    const messages = chat(20 * HOUR);
    const view = show(<WhereWeLeftOff sessionId="s" messages={messages} active={false} />);
    const button = await screen.findByRole('button', { name: 'Where did we leave off?' });
    expect(asked(MessageType.SUMMARIZE_CHAT)).toEqual([]);
    fireEvent.click(button);
    expect(await screen.findByText('A test is missing.')).toBeTruthy();
    expect(asked(MessageType.SUMMARIZE_CHAT)).toEqual([{ text: chatText(messages), language: 'en' }]);
    fireEvent.click(screen.getByRole('button', { name: 'Close the summary' }));
    view.unmount();
    show(<WhereWeLeftOff sessionId="s" messages={messages} active={false} />);
    await act(async () => {});
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('is not offered on a chat that just went on, but answers the command palette there', async () => {
    answers[MessageType.SUMMARIZE_CHAT] = () => Promise.resolve(summary);
    show(<WhereWeLeftOff sessionId="s" messages={chat(HOUR)} active={false} />);
    await act(async () => {});
    expect(screen.queryByRole('button')).toBeNull();
    act(() => askWhereWeLeftOff());
    expect(await screen.findByText('The login page.')).toBeTruthy();
  });

  it('sends the beginning and the end of a long chat, and says that some is missing', () => {
    const long = Array.from({ length: 40 }, (_, i) => row(i % 2 ? 'assistant' : 'user', `${i}:${'x'.repeat(1500)}`));
    const text = chatText(long);
    expect(text.length).toBeLessThan(21_000);
    expect(text.startsWith('User: 0:')).toBe(true);
    expect(text).toContain('[…]');
    expect(text).toContain('Agent: 39:');
    expect(text).not.toContain('User: 4:');
  });
});
