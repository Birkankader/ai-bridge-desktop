import { afterEach, describe, it, expect, vi } from 'vitest';
import type { ReactElement } from 'react';
import { render } from '@testing-library/react';
import { PanelItemType } from '@/types/commandPalette';
import { InputModeValues } from '@/types/chatInput';
import { SessionState } from '@/types';
import { i18n } from '@/i18n';
import { SET_COMPOSER_DRAFT_EVENT } from '@/pages/ChatPage/ChatInput/composerEvents';
import type { NativeCommand } from '@/shared';
import { BrokenCommandItem, CustomCommand, getCustomCommandItems } from '../items';
import type { CommandPaletteServices } from '../../../types';

function makeServices(input: string) {
  const sendMessage = vi.fn();
  const services: CommandPaletteServices = {
    chatStream: {
      messages: [],
      isStreaming: false,
      input,
      setInput: vi.fn(),
      sendMessage,
      runControlRequestCommand: vi.fn(),
      stop: vi.fn(),
      runningWork: { busy: false, replying: false, queued: 0, children: 0, goal: false },
      pauseGoal: vi.fn(),
      continue: vi.fn(),
      clearMessages: vi.fn(),
      resetStreamState: vi.fn(),
      resetForSessionSwitch: vi.fn(),
    },
    session: {
      currentSessionId: null,
      sessionState: SessionState.Idle,
      workingDirectory: '/tmp',
      inputMode: InputModeValues.BYPASS,
      setSessionState: vi.fn(),
      resetToNewSession: vi.fn(),
    },
    adapter: {
      openNewTab: vi.fn().mockResolvedValue(undefined),
      openSettings: vi.fn().mockResolvedValue(undefined),
      openTerminal: vi.fn().mockResolvedValue(undefined),
    },
    ui: { confirm: vi.fn().mockResolvedValue(true) },
    workflowState: { openPanel: vi.fn() },
  };
  return { services, sendMessage };
}

const command: NativeCommand = {
  name: 'review',
  description: 'Review the staged diff',
  body: 'Review the staged diff. Pay attention to $ARGUMENTS.',
  problem: null,
};

afterEach(() => {
  vi.restoreAllMocks();
});

describe('the user\'s own commands', () => {
  it('sends the body as the user message, with $ARGUMENTS replaced', async () => {
    const { services, sendMessage } = makeServices('/review the tests');
    const item = new CustomCommand(command, 0);
    item._bind(() => services);
    expect(item.label).toBe('/review');
    expect(item.description).toBe('Review the staged diff');
    await item.execute();
    expect(sendMessage).toHaveBeenCalledWith(
      'Review the staged diff. Pay attention to the tests.',
      InputModeValues.BYPASS,
    );
  });

  it('completes a partial name to "/review " and sends nothing', async () => {
    const dispatched: CustomEvent[] = [];
    const spy = vi.spyOn(window, 'dispatchEvent').mockImplementation((event: Event) => {
      dispatched.push(event as CustomEvent);
      return true;
    });
    const { services, sendMessage } = makeServices('/rev');
    const item = new CustomCommand(command, 0);
    item._bind(() => services);
    await item.execute();
    expect(sendMessage).not.toHaveBeenCalled();
    const completed = dispatched.find(event => event.type === SET_COMPOSER_DRAFT_EVENT);
    expect(completed?.detail).toEqual({ text: '/review ' });
    spy.mockRestore();
  });

  it('completes the full name typed with no space instead of sending it', async () => {
    const dispatched: CustomEvent[] = [];
    const spy = vi.spyOn(window, 'dispatchEvent').mockImplementation((event: Event) => {
      dispatched.push(event as CustomEvent);
      return true;
    });
    const { services, sendMessage } = makeServices('/review');
    const item = new CustomCommand(command, 0);
    item._bind(() => services);
    await item.execute();
    expect(sendMessage).not.toHaveBeenCalled();
    expect(dispatched.find(event => event.type === SET_COMPOSER_DRAFT_EVENT)?.detail)
      .toEqual({ text: '/review ' });
    spy.mockRestore();
  });

  it('sends with the placeholder empty once the name is followed by a space', async () => {
    const { services, sendMessage } = makeServices('/review ');
    const item = new CustomCommand(command, 0);
    item._bind(() => services);
    await item.execute();
    expect(sendMessage).toHaveBeenCalledWith(
      'Review the staged diff. Pay attention to .',
      InputModeValues.BYPASS,
    );
  });

  it('sends a body without the placeholder at once', async () => {
    const { services, sendMessage } = makeServices('/status');
    const item = new CustomCommand(
      { name: 'status', description: 'Where things stand', body: 'Summarise the state.', problem: null },
      0,
    );
    item._bind(() => services);
    await item.execute();
    expect(sendMessage).toHaveBeenCalledWith('Summarise the state.', InputModeValues.BYPASS);
  });

  it('does not treat a longer command name as arguments', async () => {
    const dispatched: CustomEvent[] = [];
    const spy = vi.spyOn(window, 'dispatchEvent').mockImplementation((event: Event) => {
      dispatched.push(event as CustomEvent);
      return true;
    });
    const { services, sendMessage } = makeServices('/reviewer now');
    const item = new CustomCommand(command, 0);
    item._bind(() => services);
    await item.execute();
    expect(sendMessage).not.toHaveBeenCalled();
    expect(dispatched.find(event => event.type === SET_COMPOSER_DRAFT_EVENT)?.detail)
      .toEqual({ text: '/review ' });
    spy.mockRestore();
  });

  it('lists a broken file disabled with its reason and never runs it', async () => {
    const items = getCustomCommandItems([
      { name: 'broken', description: '', body: '', problem: 'too_large' },
      command,
    ]);
    const [broken, runnable] = items;
    expect(broken.type).toBe(PanelItemType.Command);
    expect(broken.disabled).toBe(true);
    expect(broken.label).toBe('/broken');
    expect(runnable.disabled).toBe(false);
    expect(runnable).toBeInstanceOf(CustomCommand);
    await broken.execute();
  });

  it("shows a skill's argument hint muted after its name, and nothing without one", () => {
    const hinted = new CustomCommand({ ...command, argumentHint: '<version> [notes]' }, 0);
    expect(hinted.labelSuffix).toBeDefined();
    const { container } = render(hinted.labelSuffix!() as ReactElement);
    const hint = container.querySelector('span');
    expect(hint?.textContent).toBe('<version> [notes]');
    expect(hint?.getAttribute('dir')).toBe('auto');
    expect(hint?.className).toContain('text-text-tertiary');
    for (const argumentHint of [undefined, null, '', '   ']) {
      expect(new CustomCommand({ ...command, argumentHint }, 0).labelSuffix).toBeUndefined();
    }
    // A hint is display only: the panel row and what is sent are the same as without it.
    expect(hinted.label).toBe('/review');
  });

  it('keeps the reason text in the current language', () => {
    const [broken] = getCustomCommandItems([
      { name: 'broken', description: '', body: '', problem: 'symlink' },
    ]);
    expect((broken as BrokenCommandItem).description).toBe(
      i18n.t('commandPalette:customCommands.problem.symlink'),
    );
  });
});
