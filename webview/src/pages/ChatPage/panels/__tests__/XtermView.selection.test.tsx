import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { ILink, ILinkProvider } from '@xterm/xterm';

const fake = vi.hoisted(() => {
  const state = {
    selection: '',
    line: '',
    onSelection: () => {},
    provider: null as unknown,
    keys: (_event: KeyboardEvent) => true as boolean,
  };
  const term = {
    cols: 80,
    rows: 24,
    options: {} as Record<string, unknown>,
    buffer: {
      active: {
        viewportY: 0,
        baseY: 0,
        getLine: (y: number) => (y === 0
          ? {
              isWrapped: false,
              length: state.line.length,
              getCell: (x: number) => ({ getChars: () => state.line[x] ?? '', getWidth: () => 1 }),
            }
          : undefined),
      },
    },
    loadAddon: () => {},
    open: () => {},
    dispose: () => {},
    write: () => {},
    paste: () => {},
    getSelection: () => state.selection,
    clearSelection: vi.fn(() => {
      state.selection = '';
      state.onSelection();
    }),
    registerLinkProvider: (provider: unknown) => {
      state.provider = provider;
      return { dispose: () => {} };
    },
    scrollToBottom: () => {},
    attachCustomKeyEventHandler: (handler: (event: KeyboardEvent) => boolean) => {
      state.keys = handler;
    },
    onData: () => ({ dispose: () => {} }),
    onResize: () => ({ dispose: () => {} }),
    onSelectionChange: (callback: () => void) => {
      state.onSelection = callback;
      return { dispose: () => {} };
    },
  };
  return { state, term };
});

const adapter = vi.hoisted(() => ({
  openUrl: vi.fn(async () => undefined),
  openFile: vi.fn(async () => undefined),
}));
const composer = vi.hoisted(() => ({ insertIntoComposer: vi.fn() }));
const toaster = vi.hoisted(() => ({ error: vi.fn() }));

vi.mock('@xterm/xterm', () => ({
  Terminal: class {
    constructor() {
      return fake.term;
    }
  },
}));
vi.mock('@xterm/addon-fit', () => ({ FitAddon: class { fit() {} } }));
vi.mock('@/adapters', () => ({ getAdapter: () => adapter }));
vi.mock('../../ChatInput/composerEvents', () => composer);
vi.mock('react-hot-toast', () => ({ default: toaster }));

import XtermView from '../XtermView';

function view(workingDir: string | null = 'D:/work') {
  render(
    <XtermView
      terminalId="t1"
      dark={false}
      fontSize={14}
      platform={null}
      workingDir={workingDir}
      onInput={vi.fn()}
      onResize={vi.fn()}
      register={vi.fn()}
    />,
  );
}

function select(text: string) {
  act(() => {
    fake.state.selection = text;
    fake.state.onSelection();
  });
}

const addToChat = () => screen.queryByRole('button', { name: 'Add to chat' });

function linkFor(line: string): ILink {
  fake.state.line = line;
  let links: ILink[] | undefined;
  (fake.state.provider as ILinkProvider).provideLinks(1, (found) => {
    links = found;
  });
  return links![0];
}

const controlKey = (key: string) => new KeyboardEvent('keydown', { key, ctrlKey: true, shiftKey: true, cancelable: true });

describe('the terminal and the chat', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    fake.state.selection = '';
    vi.stubGlobal('ResizeObserver', class {
      observe() {}
      disconnect() {}
    });
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
  });

  it('offers the selection to the chat only while there is one', () => {
    view();
    expect(addToChat()).toBeNull();
    select('   ');
    expect(addToChat()).toBeNull();
    select('error: boom');
    expect(addToChat()).not.toBeNull();
  });

  it('puts a selection into the draft and clears it, without taking it away on press', () => {
    view();
    select('error: boom  ');
    const button = addToChat()!;
    // The press would otherwise move the focus and lose the selection before the click.
    expect(fireEvent.mouseDown(button)).toBe(false);
    fireEvent.click(button);
    expect(composer.insertIntoComposer).toHaveBeenCalledWith('```text\nerror: boom\n```');
    expect(fake.term.clearSelection).toHaveBeenCalled();
    expect(addToChat()).toBeNull();
  });

  it('sends the selection with Ctrl+Shift+L and leaves the key to the shell without one', () => {
    view();
    expect(fake.state.keys(controlKey('l'))).toBe(true);
    expect(composer.insertIntoComposer).not.toHaveBeenCalled();
    select('some output');
    expect(fake.state.keys(controlKey('L'))).toBe(false);
    expect(composer.insertIntoComposer).toHaveBeenCalledWith('```text\nsome output\n```');
  });

  it('opens a web link through the OS opener', () => {
    view();
    const link = linkFor('https://example.com/a');
    link.activate(new MouseEvent('click', { ctrlKey: true }), link.text);
    expect(adapter.openUrl).toHaveBeenCalledWith('https://example.com/a');
    expect(adapter.openFile).not.toHaveBeenCalled();
  });

  it('opens a relative path against the shell\'s folder, at its line', () => {
    view();
    const link = linkFor('src/app.ts:12:3');
    link.activate(new MouseEvent('click', { ctrlKey: true }), link.text);
    expect(adapter.openFile).toHaveBeenCalledWith('D:/work/src/app.ts', 12, 3);
  });

  it('says so when the file cannot be opened', async () => {
    adapter.openFile.mockRejectedValueOnce(new Error('not found'));
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {});
    view();
    const link = linkFor('src/gone.ts:1');
    link.activate(new MouseEvent('click', { ctrlKey: true }), link.text);
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(toaster.error).toHaveBeenCalledTimes(1);
    quiet.mockRestore();
  });
});
