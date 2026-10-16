import { describe, it, expect } from 'vitest';
import { navigableSends } from '../navigableSends';
import { LoadedMessageType } from '../../../../dto/common';
import type { LoadedMessageDto } from '../../../../types';

function typed(uuid: string, content: unknown = 'hello', extra: Record<string, unknown> = {}): LoadedMessageDto {
  return { type: LoadedMessageType.User, uuid, message: { role: 'user', content }, ...extra } as unknown as LoadedMessageDto;
}

function assistant(uuid: string): LoadedMessageDto {
  return { type: LoadedMessageType.Assistant, uuid, message: { role: 'assistant', content: [] } } as unknown as LoadedMessageDto;
}

function toolResult(uuid: string): LoadedMessageDto {
  return typed(uuid, [{ type: 'tool_result', tool_use_id: `t-${uuid}`, content: 'ok' }], { toolUseResult: { stdout: 'ok' } });
}

describe('navigableSends', () => {
  it('lists the user sends in order with their text', () => {
    expect(navigableSends([
      typed('u-1', 'first question'),
      assistant('a-1'),
      toolResult('t-1'),
      typed('u-2', 'second question'),
    ])).toEqual([
      { uuid: 'u-1', preview: 'first question' },
      { uuid: 'u-2', preview: 'second question' },
    ]);
  });

  it('skips entries the user did not send or that do not draw as their bubble', () => {
    const sends = navigableSends([
      typed('queued', 'later', { deliveryState: 'queued' }),
      typed('synthetic', 'cli wrote this', { isSynthetic: true }),
      typed('peer', 'peer report', { origin: { kind: 'peer' } }),
      typed('interrupted', '[Request interrupted by user]'),
      typed('interrupted-tool', '[Request interrupted by user for tool use]'),
      typed('model', '<command-name>/model</command-name><command-args>opus</command-args>'),
      typed('stdout', '<local-command-stdout>Set model to opus</local-command-stdout>'),
      typed('empty', '   '),
      typed('kept', 'real message'),
    ]);
    expect(sends.map(send => send.uuid)).toEqual(['kept']);
  });

  it('shows a slash command with its arguments', () => {
    const [send] = navigableSends([typed('cmd', '<command-name>/review</command-name><command-args>src/app.ts</command-args>')]);
    expect(send.preview.startsWith('/review')).toBe(true);
  });

  it('keeps an image-only send with an empty preview', () => {
    const image = { type: 'image', source: { type: 'base64', media_type: 'image/png', data: 'AAAA' } };
    expect(navigableSends([typed('img', [image])])).toEqual([{ uuid: 'img', preview: '' }]);
  });

  it('collapses whitespace and shortens long text', () => {
    const [send] = navigableSends([typed('long', `line one\n\n${'x'.repeat(200)}`)]);
    expect(send.preview).not.toContain('\n');
    expect(send.preview.length).toBe(120);
    expect(send.preview.endsWith('…')).toBe(true);
  });
});
