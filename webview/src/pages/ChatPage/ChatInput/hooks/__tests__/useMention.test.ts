import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, act, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

// ---------------------------------------------------------------------------
// BridgeContext mock — LIST_PROJECT_FILES resolves with a fixed file/dir set so
// selectResult has populated results to act on.
// ---------------------------------------------------------------------------

interface ProjectFile {
  relativePath: string;
  type: string;
  matchIndices?: number[];
}

let projectFiles: ProjectFile[] = [];

const sendMock = vi.fn((type: string) => {
  if (type === MessageType.LIST_PROJECT_FILES) {
    return Promise.resolve({ requestId: 'r', files: projectFiles });
  }
  return Promise.resolve({});
});

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: true,
    send: sendMock,
    subscribe: vi.fn(() => vi.fn()),
    lastError: null,
  }),
}));

// Imported AFTER vi.mock so the mock is wired first.
import {
  useMention,
  buildMentionToken,
  MentionResult,
  MentionItemType,
} from '../useMention';

interface HarnessParams {
  value: string;
  onChange: (next: string) => void;
  onInsertMention: (token: string, caretOffset: number) => void;
}

function renderMention(params: HarnessParams) {
  return renderHook(
    (props: HarnessParams) =>
      useMention({
        workingDirectory: '/work',
        value: props.value,
        onChange: props.onChange,
        onInsertMention: props.onInsertMention,
      }),
    { initialProps: params },
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.useRealTimers();
  projectFiles = [];
});

afterEach(() => {
  vi.useRealTimers();
});

// ---------------------------------------------------------------------------
// Pure helper: buildMentionToken
// ---------------------------------------------------------------------------

describe('buildMentionToken', () => {
  it('prefixes @ and returns the relativePath for a file', () => {
    const result = new MentionResult({ relativePath: 'src/App.tsx', type: MentionItemType.File });
    expect(buildMentionToken(result)).toBe('@src/App.tsx');
  });

  it('prefixes @ and adds a trailing slash for a directory', () => {
    const result = new MentionResult({ relativePath: 'src/utils', type: MentionItemType.Directory });
    expect(buildMentionToken(result)).toBe('@src/utils/');
  });

  it('does not double the trailing slash for a directory that already ends with /', () => {
    const result = new MentionResult({ relativePath: 'src/utils/', type: MentionItemType.Directory });
    expect(buildMentionToken(result)).toBe('@src/utils/');
  });

  // The CLI ends an unquoted @ token at whitespace; it reads @"..." as one token.
  it('quotes a file whose path has a space, so the CLI attaches it', () => {
    const result = new MentionResult({ relativePath: 'docs/my notes.md', type: MentionItemType.File });
    expect(buildMentionToken(result)).toBe('@"docs/my notes.md"');
  });

  it('quotes a folder with its slash inside the quotes', () => {
    const result = new MentionResult({ relativePath: 'my docs', type: MentionItemType.Directory });
    expect(buildMentionToken(result)).toBe('@"my docs/"');
  });
});

describe('useMention — a path with a space', () => {
  it('writes the quoted token into the composer and reports that same token for highlighting', async () => {
    projectFiles = [{ relativePath: 'docs/my notes.md', type: 'file' }];
    const onChange = vi.fn();
    const onInsertMention = vi.fn();
    const { result } = renderMention({ value: 'read @notes', onChange, onInsertMention });

    act(() => {
      result.current.detectMention('read @notes', 11);
    });
    await waitFor(() => expect(result.current.results.length).toBe(1));
    act(() => {
      result.current.selectResult(0);
    });

    expect(onChange).toHaveBeenCalledWith('read @"docs/my notes.md" ');
    expect(onInsertMention).toHaveBeenCalledWith(
      '@"docs/my notes.md"',
      'read @"docs/my notes.md" '.length,
      'read @"docs/my notes.md" ',
    );
  });

  it('keeps the menu open while the user types a quoted query with spaces, and searches for the words', async () => {
    projectFiles = [{ relativePath: 'my docs/a b.md', type: 'file' }];
    const onChange = vi.fn();
    const { result } = renderMention({ value: '@"my d', onChange, onInsertMention: vi.fn() });

    act(() => {
      result.current.detectMention('@"my d', 6);
    });
    expect(result.current.isActive).toBe(true);
    await waitFor(() => expect(result.current.results.length).toBe(1));
    expect(sendMock).toHaveBeenCalledWith(
      MessageType.LIST_PROJECT_FILES,
      expect.objectContaining({ query: 'my d' }),
    );
  });

  it('replaces the typed quote along with the query when a result is chosen', async () => {
    projectFiles = [{ relativePath: 'my docs/a b.md', type: 'file' }];
    const onChange = vi.fn();
    const onInsertMention = vi.fn();
    const { result } = renderMention({ value: 'see @"my d', onChange, onInsertMention });

    act(() => {
      result.current.detectMention('see @"my d', 10);
    });
    await waitFor(() => expect(result.current.results.length).toBe(1));
    act(() => {
      result.current.selectResult(0);
    });

    expect(onChange).toHaveBeenCalledWith('see @"my docs/a b.md" ');
    expect(onInsertMention).toHaveBeenCalledWith('@"my docs/a b.md"', 'see @"my docs/a b.md" '.length, 'see @"my docs/a b.md" ');
  });

  it('ends the mention at the closing quote', async () => {
    projectFiles = [{ relativePath: 'my docs/a b.md', type: 'file' }];
    const { result } = renderMention({ value: '@"my docs/a b.md" ', onChange: vi.fn(), onInsertMention: vi.fn() });

    act(() => {
      result.current.detectMention('@"my d', 6);
    });
    expect(result.current.isActive).toBe(true);
    act(() => {
      result.current.detectMention('@"my docs/a b.md" ', 18);
    });
    expect(result.current.isActive).toBe(false);
  });

  it('completes a path with a space with Tab by opening a quote, so the mention stays one token', async () => {
    projectFiles = [{ relativePath: 'my docs', type: 'directory' }];
    const onChange = vi.fn();
    const { result } = renderMention({ value: '@my', onChange, onInsertMention: vi.fn() });

    act(() => {
      result.current.detectMention('@my', 3);
    });
    await waitFor(() => expect(result.current.results.length).toBe(1));
    const preventDefault = vi.fn();
    act(() => {
      result.current.handleKeyDown({ key: 'Tab', preventDefault } as unknown as Parameters<typeof result.current.handleKeyDown>[0]);
    });

    expect(onChange).toHaveBeenCalledWith('@"my docs/');
  });
});

// ---------------------------------------------------------------------------
// selectResult — inline insertion
// ---------------------------------------------------------------------------

describe('useMention — selectResult', () => {
  it('replaces @query with "@relativePath " and fires onInsertMention for a file', async () => {
    projectFiles = [{ relativePath: 'src/App.tsx', type: 'file' }];
    const onChange = vi.fn();
    const onInsertMention = vi.fn();

    const { result } = renderMention({ value: '@App', onChange, onInsertMention });

    act(() => {
      result.current.detectMention('@App', 4);
    });

    await waitFor(() => expect(result.current.results.length).toBe(1));

    act(() => {
      result.current.selectResult(0);
    });

    expect(onChange).toHaveBeenCalledWith('@src/App.tsx ');
    // The inserted value rides along so the caller can re-run caret-dependent
    // checks (e.g. reopening the slash panel) without waiting for a rerender.
    expect(onInsertMention).toHaveBeenCalledWith(
      '@src/App.tsx',
      '@src/App.tsx '.length,
      '@src/App.tsx ',
    );
  });

  it('uses a trailing-slash token for a directory', async () => {
    projectFiles = [{ relativePath: 'src/utils', type: 'directory' }];
    const onChange = vi.fn();
    const onInsertMention = vi.fn();

    const { result } = renderMention({ value: '@utils', onChange, onInsertMention });

    act(() => {
      result.current.detectMention('@utils', 6);
    });

    await waitFor(() => expect(result.current.results.length).toBe(1));

    act(() => {
      result.current.selectResult(0);
    });

    expect(onChange).toHaveBeenCalledWith('@src/utils/ ');
    expect(onInsertMention).toHaveBeenCalledWith(
      '@src/utils/',
      '@src/utils/ '.length,
      '@src/utils/ ',
    );
  });

  it('preserves surrounding text when the @mention is mid-string', async () => {
    projectFiles = [{ relativePath: 'src/App.tsx', type: 'file' }];
    const onChange = vi.fn();
    const onInsertMention = vi.fn();

    // "see @App now" — caret after "@App" (index 8).
    const { result } = renderMention({ value: 'see @App now', onChange, onInsertMention });

    act(() => {
      result.current.detectMention('see @App now', 8);
    });

    await waitFor(() => expect(result.current.results.length).toBe(1));

    act(() => {
      result.current.selectResult(0);
    });

    expect(onChange).toHaveBeenCalledWith('see @src/App.tsx  now');
    // caret sits just past "@src/App.tsx " — triggerIndex(4) + token(12) + space(1) = 17
    expect(onInsertMention).toHaveBeenCalledWith('@src/App.tsx', 17, 'see @src/App.tsx  now');
  });

  it('closes the dropdown after selecting', async () => {
    projectFiles = [{ relativePath: 'src/App.tsx', type: 'file' }];
    const onChange = vi.fn();
    const onInsertMention = vi.fn();

    const { result } = renderMention({ value: '@App', onChange, onInsertMention });

    act(() => {
      result.current.detectMention('@App', 4);
    });

    await waitFor(() => expect(result.current.results.length).toBe(1));

    act(() => {
      result.current.selectResult(0);
    });

    expect(result.current.isActive).toBe(false);
  });
});

// ---------------------------------------------------------------------------
// search — matchIndices passthrough (raw data preservation: forward backend value unchanged)
// ---------------------------------------------------------------------------

describe('useMention — matchIndices passthrough', () => {
  it('carries matchIndices from the backend response onto MentionResult unchanged', async () => {
    projectFiles = [
      { relativePath: 'webview/src/adapters/BrowserAdapter.ts', type: 'file', matchIndices: [21, 22, 28, 29] },
    ];
    const onChange = vi.fn();
    const onInsertMention = vi.fn();

    const { result } = renderMention({ value: '@bad', onChange, onInsertMention });

    act(() => {
      result.current.detectMention('@bad', 4);
    });

    await waitFor(() => expect(result.current.results.length).toBe(1));

    expect(result.current.results[0].matchIndices).toEqual([21, 22, 28, 29]);
  });

  it('leaves matchIndices undefined when the backend response omits it', async () => {
    projectFiles = [{ relativePath: 'src/App.tsx', type: 'file' }];
    const onChange = vi.fn();
    const onInsertMention = vi.fn();

    const { result } = renderMention({ value: '@App', onChange, onInsertMention });

    act(() => {
      result.current.detectMention('@App', 4);
    });

    await waitFor(() => expect(result.current.results.length).toBe(1));

    expect(result.current.results[0].matchIndices).toBeUndefined();
  });
});
