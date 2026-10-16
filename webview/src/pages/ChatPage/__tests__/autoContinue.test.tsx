import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import { AUTO_CONTINUE_PROMPT } from '@/shared';
import { LoadedMessageType } from '../../../dto/common';
import type { LoadedMessageDto } from '../../../types';
import { groupIntoSendSections } from '../groupIntoSendSections';
import { findNewestUserUuid, isUserSend } from '../paging';
import { isAutoContinueMessage } from '../message-renderers/utils/autoContinue';

vi.mock('@/contexts/CliConfigContext', () => ({
  useCliConfig: () => ({ controlResponse: null }),
}));

import { UserMessageRenderer } from '../message-renderers/UserMessageRenderer';

function user(uuid: string, content: unknown): LoadedMessageDto {
  return { type: LoadedMessageType.User, uuid, message: { role: 'user', content } } as unknown as LoadedMessageDto;
}
const assistant = (uuid: string) => ({ type: LoadedMessageType.Assistant, uuid } as LoadedMessageDto);

describe('a reply resumed after a temporary API failure', () => {
  beforeEach(async () => { await i18n.changeLanguage('en'); });

  it('is recognized live, after a reload, and with the IDE context the send path may prepend', () => {
    expect(isAutoContinueMessage(user('a', AUTO_CONTINUE_PROMPT))).toBe(true);
    expect(isAutoContinueMessage(user('b', [{ type: 'text', text: AUTO_CONTINUE_PROMPT }]))).toBe(true);
    expect(isAutoContinueMessage(user('c', `<ide_opened_file>The user opened the file /p/a.ts in the IDE.</ide_opened_file>\n${AUTO_CONTINUE_PROMPT}`))).toBe(true);
    expect(isAutoContinueMessage(user('d', 'continue'))).toBe(false);
    expect(isAutoContinueMessage(user('e', `${AUTO_CONTINUE_PROMPT} and also refactor this`))).toBe(false);
    expect(isAutoContinueMessage(assistant('f'))).toBe(false);
  });

  it('continues the send it interrupted instead of opening a new section or moving the scroll anchor', () => {
    const messages = [user('u-1', 'build the feature'), assistant('a-1'), user('auto', AUTO_CONTINUE_PROMPT), assistant('a-2')];
    expect(isUserSend(messages[2])).toBe(false);
    const sections = groupIntoSendSections(messages);
    expect(sections).toHaveLength(1);
    expect(sections[0].head?.uuid).toBe('u-1');
    expect(sections[0].body.map(message => message.uuid)).toEqual(['a-1', 'auto', 'a-2']);
    expect(findNewestUserUuid(messages)).toBe('u-1');
  });

  it('renders as a slim notice rather than a user bubble', () => {
    render(<UserMessageRenderer message={user('auto', AUTO_CONTINUE_PROMPT)} />);
    expect(screen.getByText('Resumed where the reply was interrupted')).toBeInTheDocument();
    expect(screen.queryByText(AUTO_CONTINUE_PROMPT)).toBeNull();
  });
});
