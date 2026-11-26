import { describe, it, expect, vi } from 'vitest';
import { ControlRequestSlashCommand } from '../ControlRequestCommands';
import { CONTROL_REQUEST_COMMANDS } from '@/shared';
import { InputModeValues } from '@/types/chatInput';
import { SessionState } from '@/types';
import type { CommandPaletteServices } from '../../../types';

function makeServices(input: string, admitted: boolean) {
  const setInput = vi.fn();
  const runControlRequestCommand = vi.fn().mockResolvedValue(admitted);
  const services: CommandPaletteServices = {
    chatStream: {
      messages: [],
      isStreaming: false,
      input,
      setInput,
      sendMessage: vi.fn(),
      runControlRequestCommand,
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
      inputMode: InputModeValues.ASK_BEFORE_EDIT,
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
  return { services, setInput, runControlRequestCommand };
}

function makeCommand(services: CommandPaletteServices): ControlRequestSlashCommand {
  const command = new ControlRequestSlashCommand(CONTROL_REQUEST_COMMANDS.find(c => c.name === 'reload-plugins')!);
  command._bind(() => services);
  return command;
}

describe('ControlRequestSlashCommand.execute', () => {
  it('runs the typed command and clears the composer once it was admitted', async () => {
    const { services, setInput, runControlRequestCommand } = makeServices('/reload-plugins', true);
    await makeCommand(services).execute();

    expect(runControlRequestCommand).toHaveBeenCalledWith('/reload-plugins', InputModeValues.ASK_BEFORE_EDIT);
    expect(setInput).toHaveBeenCalledWith('');
  });

  it('keeps what was typed when the command was refused (an update is being installed)', async () => {
    const { services, setInput, runControlRequestCommand } = makeServices('/reload-plugins', false);
    await makeCommand(services).execute();

    expect(runControlRequestCommand).toHaveBeenCalledTimes(1);
    expect(setInput).not.toHaveBeenCalled();
  });
});
