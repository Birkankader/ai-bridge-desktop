import { describe, it, expect, vi, afterEach, beforeEach } from 'vitest';

// Mock fs so the BASH_ENV tests can decide whether the shipped script "exists"
// without depending on where the suite happens to run from.
vi.mock('fs', () => ({ existsSync: vi.fn(() => true) }));

// Each spawn hands back its own emitter, so a test can fail one start the way a
// blocked exe does (an async 'error').
vi.mock('child_process', async () => {
  const { EventEmitter } = await import('events');
  return {
    spawn: vi.fn(() => new EventEmitter()),
    spawnSync: vi.fn(() => ({ status: 0 })),
  };
});

// bashEnvScriptPath resolves import.meta.url through fileURLToPath, which yields
// a POSIX path when the suite runs on mac/linux — the win32 branch it feeds needs
// a drive-letter path to mean anything, so mock fileURLToPath to give it one
// regardless of the host OS the suite happens to run on.
vi.mock('url', () => ({
  fileURLToPath: vi.fn((url: URL) => {
    const name = String(url).split('/').at(-1);
    return name === 'win-job-wrapper.ps1' || name === 'ai-bridge-job.exe'
      ? `C:\\Users\\me\\ccg\\${name}`
      : 'C:\\Users\\me\\ccg\\win-bash-env.sh';
  }),
}));

import { spawn, spawnSync, type ChildProcess } from 'child_process';
import { existsSync } from 'fs';
import { homedir } from 'os';
import { join } from 'path';
import {
  buildWin32CmdLine, jobCacheDir, resetJobHelperProbe, spawnWin32JobCli, toMsysPath, utf8BashEnv,
} from '../win-job';

const HELPER = 'C:\\Users\\me\\ccg\\ai-bridge-job.exe';

describe('buildWin32CmdLine', () => {
  it('joins command + args with single spaces (mirrors Node win32 shell:true)', () => {
    expect(buildWin32CmdLine('claude', ['-p', '--verbose'])).toBe('claude -p --verbose');
  });

  it('reproduces the chat CLI invocation verbatim (no per-arg re-quoting)', () => {
    const args = [
      '-p', '--output-format', 'stream-json', '--input-format', 'stream-json',
      '--verbose', '--include-partial-messages', '--permission-prompt-tool', 'stdio',
      '--session-id', '795f99a6-b973-4963-ba19-84f095c1ff74',
    ];
    expect(buildWin32CmdLine('claude', args)).toBe(
      'claude -p --output-format stream-json --input-format stream-json --verbose ' +
        '--include-partial-messages --permission-prompt-tool stdio ' +
        '--session-id 795f99a6-b973-4963-ba19-84f095c1ff74',
    );
  });

  it('returns the bare command when there are no args', () => {
    expect(buildWin32CmdLine('claude', [])).toBe('claude');
  });
});

const lastSpawn = () => {
  const [command, args, options] = vi.mocked(spawn).mock.calls.at(-1)!;
  return { command, args, options: options as { shell?: boolean; env?: NodeJS.ProcessEnv } };
};

describe('spawnWin32JobCli through the native helper', () => {
  const sessionId = '795f99a6-b973-4963-ba19-84f095c1ff74';

  afterEach(() => {
    vi.mocked(spawn).mockClear();
    vi.mocked(spawnSync).mockClear();
    vi.mocked(spawnSync).mockReturnValue({ status: 0 } as ReturnType<typeof spawnSync>);
    vi.mocked(existsSync).mockReturnValue(true);
    resetJobHelperProbe();
  });

  it('starts the helper with the sessionId as its only argument, for the orphan sweep', () => {
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    const { command, args, options } = lastSpawn();
    expect(command).toBe(HELPER);
    expect(args).toEqual([sessionId]);
    expect(options.shell).toBe(false);
  });

  it('hands the helper the same environment as the PowerShell wrapper', () => {
    spawnWin32JobCli('claude', ['-p', '--verbose'], sessionId, {
      env: { PATH: 'C:\\bin', AI_BRIDGE_JOB_CMDLINE: 'other' },
    });
    const { env } = lastSpawn().options;
    expect(env?.AI_BRIDGE_JOB_CMDLINE).toBe('claude -p --verbose');
    expect(env?.AI_BRIDGE_JOB_CACHE_DIR).toBe(jobCacheDir());
    expect(env?.PATH).toBe('C:\\bin');
  });

  it('probes the helper once per backend, not once per chat', () => {
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    expect(spawnSync).toHaveBeenCalledTimes(1);
    expect(vi.mocked(spawnSync).mock.calls[0].slice(0, 2)).toEqual([HELPER, ['--probe']]);
    expect(vi.mocked(spawn).mock.calls.map(([command]) => command)).toEqual([HELPER, HELPER]);
  });

  it.each([
    ['exits non-zero', { status: 3 }],
    ['cannot be started at all', { status: null, error: new Error('spawnSync EPERM') }],
    ['times out', { status: null, signal: 'SIGTERM' }],
  ])('keeps the PowerShell wrapper when the probe %s', (_, result) => {
    vi.mocked(spawnSync).mockReturnValue(result as ReturnType<typeof spawnSync>);
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    expect(error).toHaveBeenCalledTimes(1);
    error.mockRestore();
    expect(lastSpawn().command).toBe('powershell.exe');
    expect(spawnSync).toHaveBeenCalledTimes(1);
  });

  it('does not probe a helper that is not shipped', () => {
    vi.mocked(existsSync).mockImplementation((path) => !String(path).endsWith('.exe'));
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    expect(spawnSync).not.toHaveBeenCalled();
    expect(lastSpawn().command).toBe('powershell.exe');
  });

  it('moves later chats to the PowerShell wrapper once a helper start fails', () => {
    const proc = spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    expect(lastSpawn().command).toBe(HELPER);
    (proc as ChildProcess).emit('error', new Error('spawn EPERM'));
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    expect(lastSpawn().command).toBe('powershell.exe');
  });
});

describe('spawnWin32JobCli through the PowerShell wrapper', () => {
  const sessionId = '795f99a6-b973-4963-ba19-84f095c1ff74';
  // These cases are about the wrapper, so no helper is shipped.
  const withoutHelper = () => {
    vi.mocked(existsSync).mockImplementation((path) => !String(path).endsWith('.exe'));
  };

  beforeEach(withoutHelper);

  afterEach(() => {
    vi.mocked(spawn).mockClear();
    withoutHelper();
    resetJobHelperProbe();
  });

  it('keeps the wrapper argv the orphan sweep matches on: the sessionId rides last', () => {
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    const { command, args, options } = lastSpawn();
    expect(command).toBe('powershell.exe');
    expect(args).toEqual([
      '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
      '-File', 'C:\\Users\\me\\ccg\\win-job-wrapper.ps1', sessionId,
    ]);
    expect(options.shell).toBe(false);
  });

  it('hands the wrapper the CLI command line and the interop cache in the data dir', () => {
    spawnWin32JobCli('claude', ['-p', '--verbose'], sessionId, { env: { PATH: 'C:\\bin' } });
    const { env } = lastSpawn().options;
    expect(env?.AI_BRIDGE_JOB_CMDLINE).toBe('claude -p --verbose');
    expect(env?.AI_BRIDGE_JOB_CACHE_DIR).toBe(join(homedir(), '.ai-bridge', 'win-job-cache'));
    expect(env?.AI_BRIDGE_JOB_CACHE_DIR).toBe(jobCacheDir());
    expect(env?.PATH).toBe('C:\\bin');
  });

  it('does not let an inherited wrapper environment redirect this launch', () => {
    // A backend started from inside a chat's Bash tool inherits that chat's values.
    spawnWin32JobCli('claude', ['-p'], sessionId, {
      env: { AI_BRIDGE_JOB_CMDLINE: 'other', AI_BRIDGE_JOB_CACHE_DIR: 'C:\\elsewhere' },
    });
    const { env } = lastSpawn().options;
    expect(env?.AI_BRIDGE_JOB_CMDLINE).toBe('claude -p');
    expect(env?.AI_BRIDGE_JOB_CACHE_DIR).toBe(jobCacheDir());
  });

  it('falls back to the plain shell spawn when the wrapper asset is missing', () => {
    vi.mocked(existsSync).mockReturnValue(false);
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    spawnWin32JobCli('claude', ['-p'], sessionId, { env: {} });
    error.mockRestore();
    const { command, args, options } = lastSpawn();
    expect(command).toBe('claude');
    expect(args).toEqual(['-p']);
    expect(options.shell).toBe(true);
    expect(options.env?.AI_BRIDGE_JOB_CACHE_DIR).toBeUndefined();
  });
});

describe('toMsysPath', () => {
  it('rewrites a drive letter into the /c/ form git-bash resolves', () => {
    expect(toMsysPath('C:\\Users\\me\\ccg\\win-bash-env.sh'))
      .toBe('/c/Users/me/ccg/win-bash-env.sh');
  });

  it('lowercases the drive letter (bash mount points are lowercase)', () => {
    expect(toMsysPath('D:\\tools\\x.sh')).toBe('/d/tools/x.sh');
  });

  it('accepts a forward-slash drive path, which is what import.meta.url yields', () => {
    expect(toMsysPath('C:/Users/me/x.sh')).toBe('/c/Users/me/x.sh');
  });

  it('still normalizes separators on a path that carries no drive letter', () => {
    expect(toMsysPath('\\\\server\\share\\x.sh')).toBe('//server/share/x.sh');
  });
});

/**
 * The CLI's Bash tool decodes its subprocess output as UTF-8, but Windows console
 * programs print localized text in the legacy OEM codepage, so non-ASCII arrives as
 * U+FFFD. Setting the codepage when we spawn the CLI does NOT survive — measured on
 * ko-KR, it reads 65001 in cmd and in a bash launched from it, but drops back to 949
 * once the CLI launches the tool's own bash. bash sources $BASH_ENV on every
 * non-interactive start, which is the one hook that runs INSIDE that bash.
 */
describe('utf8BashEnv', () => {
  const realPlatform = process.platform;

  const setPlatform = (value: string) => {
    Object.defineProperty(process, 'platform', { value, configurable: true });
  };

  afterEach(() => {
    setPlatform(realPlatform);
    vi.mocked(existsSync).mockReturnValue(true);
  });

  it('points BASH_ENV at the shipped script, in the path form bash understands', () => {
    setPlatform('win32');
    const result = utf8BashEnv({});
    expect(result.BASH_ENV).toMatch(/^\/[a-z]\//);
    expect(result.BASH_ENV).toContain('win-bash-env.sh');
  });

  it('carries an existing BASH_ENV aside so the script can source it back', () => {
    setPlatform('win32');
    const result = utf8BashEnv({ BASH_ENV: '/home/me/.bashenv' });
    expect(result.AI_BRIDGE_PREV_BASH_ENV).toBe('/home/me/.bashenv');
    expect(result.BASH_ENV).toContain('win-bash-env.sh');
  });

  it('clears AI_BRIDGE_PREV_BASH_ENV when the user had no BASH_ENV', () => {
    setPlatform('win32');
    expect(utf8BashEnv({}).AI_BRIDGE_PREV_BASH_ENV).toBeUndefined();
  });

  it('preserves the original user hook when adapting an already-adapted environment', () => {
    setPlatform('win32');
    const first = utf8BashEnv({ BASH_ENV: '/home/me/.bashenv' });
    const second = utf8BashEnv(first);
    expect(second).toEqual(first);
    expect(second.AI_BRIDGE_PREV_BASH_ENV).not.toBe(second.BASH_ENV);
  });

  it('never points the previous hook at this wrapper even after repeated adaptation', () => {
    setPlatform('win32');
    const first = utf8BashEnv({});
    const second = utf8BashEnv(first);
    expect(second.BASH_ENV).toBe(first.BASH_ENV);
    expect(second.AI_BRIDGE_PREV_BASH_ENV).toBeUndefined();
    expect(utf8BashEnv({ ...first, AI_BRIDGE_PREV_BASH_ENV: first.BASH_ENV }).AI_BRIDGE_PREV_BASH_ENV).toBeUndefined();
  });

  it('recognizes native and MSYS spellings of the same Windows wrapper', () => {
    setPlatform('win32');
    const result = utf8BashEnv({
      BASH_ENV: 'C:\\Users\\me\\ccg\\win-bash-env.sh',
      AI_BRIDGE_PREV_BASH_ENV: '/home/me/.bashenv',
    });
    expect(result.AI_BRIDGE_PREV_BASH_ENV).toBe('/home/me/.bashenv');
    expect(utf8BashEnv({ BASH_ENV: result.BASH_ENV?.toUpperCase() }).AI_BRIDGE_PREV_BASH_ENV).toBeUndefined();
  });

  it('does nothing off win32, where console codepages do not exist', () => {
    setPlatform('darwin');
    expect(utf8BashEnv({ BASH_ENV: '/home/me/.bashenv' })).toEqual({});
  });

  it('does nothing when the script is missing — a lost asset must never break chat', () => {
    setPlatform('win32');
    vi.mocked(existsSync).mockReturnValue(false);
    expect(utf8BashEnv({})).toEqual({});
  });
});
