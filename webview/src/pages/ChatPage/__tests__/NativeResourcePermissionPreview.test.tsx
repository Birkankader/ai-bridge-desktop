import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { NativePermissionPreview } from '../PermissionBanner/NativePermissionPreview';
import { i18n } from '@/i18n';

afterEach(cleanup);

describe('native MCP resource permission preview', () => {
  it('names the exact server and resource with the shared effects warning', () => {
    render(
      <NativePermissionPreview
        preview={{
          tool: 'mcp_resource',
          serverName: 'Fixture',
          resourceName: 'Alpha',
          uri: 'fixture://a',
          mimeType: 'text/plain',
          transport: 'http',
          endpointOrCommand: 'http://127.0.0.1:9/mcp',
          protocolVersion: '2025-11-25',
          configRevision: 'rev-1',
          catalogueRevision: 'cat-1',
        }}
      />,
    );
    expect(screen.getByText('Fixture · Alpha')).toBeVisible();
    expect(screen.getByText('fixture://a · text/plain')).toBeVisible();
    expect(screen.getByText(i18n.t('native.mcpEffects', { ns: 'chat' }))).toBeVisible();
    expect(screen.getAllByText(/2025-11-25/).length).toBeGreaterThan(0);
  });
  it('shows the exact sampling prompt, target provider, context rule and billing warning', () => {
    render(
      <NativePermissionPreview
        preview={{
          tool: 'mcp_sampling',
          serverName: 'Fixture',
          configRevision: 'rev-1',
          transport: 'stdio',
          endpointOrCommand: 'node server.js',
          provider: { protocol: 'openai_chat_completions', endpoint: 'http://127.0.0.1:9/v1', model: 'company/model' },
          messages: [{ role: 'user', content: { type: 'text', text: 'Pick a word' } }],
          systemPrompt: 'Be terse.',
          includeContext: 'none',
          maxTokens: 4096,
        }}
      />,
    );
    expect(screen.getByText(/Server-initiated sampling · Fixture · configuration rev-1/)).toBeVisible();
    expect(screen.getByText(i18n.t('native.samplingWarning', { ns: 'chat' }))).toBeVisible();
    expect(screen.getAllByText(/company\/model/).length).toBeGreaterThan(0);
    expect(screen.getByText('Be terse.')).toBeVisible();
    expect(screen.getByText('Pick a word')).toBeVisible();
    expect(screen.getAllByText(/4096/).length).toBeGreaterThan(0);
  });

  it('draws a native file proposal as a diff instead of two full text boxes', () => {
    render(
      <NativePermissionPreview
        preview={{ tool: 'edit_file', path: '/repo/a.ts', before: 'one\ntwo\n', after: 'one\nthree\n', createsFile: false }}
      />,
    );
    expect(screen.getByText('/repo/a.ts')).toBeVisible();
    expect(screen.getAllByText(/three/).length).toBeGreaterThan(0);
    expect(screen.queryByText(i18n.t('native.before', { ns: 'chat' }))).not.toBeInTheDocument();
  });

  it('shows a command summary and the passed environment before the raw record', () => {
    render(
      <NativePermissionPreview
        preview={{ tool: 'run_command', shell: 'powershell', cwd: 'C:/work', command: 'cargo test',
          timeoutMs: 120000, environment: ['CARGO_HOME'], sandbox: 'unavailable' }}
      />,
    );
    expect(screen.getByText('cargo test')).toBeVisible();
    // A two-minute timeout reads as "2 min"; the exact milliseconds stay in the details.
    expect(screen.getByText(/2 min/)).toBeVisible();
    expect(screen.getByText(i18n.t('native.commandEnvironment', { ns: 'chat', names: 'CARGO_HOME' }))).toBeVisible();
    expect(screen.getByText(i18n.t('native.commandUnsandboxed', { ns: 'chat' }))).toBeVisible();
  });

  it('states the shell, the project-relative directory and the timeout, not a path and milliseconds', () => {
    render(
      <NativePermissionPreview
        workingDirectory="C:/work"
        homeDirectory="C:/Users/u"
        preview={{ tool: 'run_command', shell: 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
          cwd: 'C:/work/src/app', command: 'node test.js', timeoutMs: 120000, sandbox: 'unavailable' }}
      />,
    );
    const meta = screen.getByText('PowerShell · src/app · 2 min');
    // The executable's whole path is in the technical details, not on the line.
    expect(meta.textContent).not.toContain('powershell.exe');
    expect(meta.textContent).not.toContain('120000');
  });

  it('shows the working directory even at the project root, and shortens a directory outside it', () => {
    const { rerender } = render(
      <NativePermissionPreview
        workingDirectory="C:/work"
        preview={{ tool: 'run_command', shell: 'powershell', cwd: 'C:/work', command: 'cargo test', timeoutMs: 120000, sandbox: 'unavailable' }}
      />,
    );
    expect(screen.getByText('PowerShell · C:/work · 2 min')).toBeVisible();

    rerender(
      <NativePermissionPreview
        workingDirectory="C:/work"
        homeDirectory="C:/Users/u"
        preview={{ tool: 'run_command', shell: 'powershell', cwd: 'C:/Users/u/elsewhere/deep', command: 'cargo test', timeoutMs: 120000, sandbox: 'unavailable' }}
      />,
    );
    // Under the home directory the same `~` display the rail uses.
    expect(screen.getByText('PowerShell · ~/elsewhere/deep · 2 min')).toBeVisible();

    rerender(
      <NativePermissionPreview
        workingDirectory="C:/work"
        preview={{ tool: 'run_command', shell: 'powershell', cwd: 'D:/a/b/c/d', command: 'cargo test', timeoutMs: 120000, sandbox: 'unavailable' }}
      />,
    );
    expect(screen.getByText('PowerShell · …/c/d · 2 min')).toBeVisible();
  });
});

describe('native command sandbox preview', () => {
  const windowsSandbox = {
    mode: 'windows-appcontainer',
    network: 'denied',
    readWrite: ['C:/work'],
    readExecute: ['C:/Users/u/.cargo/bin'],
    systemRead: 'Windows and installed program files',
    temporary: 'TEMP and TMP point at the private temporary directory',
    limits: 'Reparse points are skipped; hardlinked files are not granted.',
    gitWorktree: 'Git metadata is outside the granted folder.',
  };
  const command = {
    tool: 'run_command',
    shell: 'powershell',
    cwd: 'C:/work',
    command: 'cargo test',
    timeoutMs: 120000,
    environment: ['CARGO_HOME'],
  };

  it('states the required Windows sandbox scope instead of claiming an unsandboxed or running command', () => {
    render(<NativePermissionPreview workingDirectory={command.cwd} preview={{ ...command, sandbox: windowsSandbox }} />);
    // One line first; the exact policy is behind it.
    expect(screen.getByText(i18n.t('native.commandSandboxSummary', { ns: 'chat' }))).toBeVisible();
    const details = document.querySelector('[data-sandbox-details]') as HTMLDetailsElement;
    expect(details).not.toBeNull();
    details.open = true;
    fireEvent(details, new Event('toggle'));
    expect(screen.getByText(i18n.t('native.commandSandboxRequired', { ns: 'chat' }))).toBeVisible();
    expect(screen.getByText(i18n.t('native.commandSandboxNetworkDenied', { ns: 'chat' }))).toBeVisible();
    expect(screen.getByText('C:/work')).toBeVisible();
    expect(screen.getByText('C:/Users/u/.cargo/bin')).toBeVisible();
    expect(screen.getByText(i18n.t('native.commandSandboxSystemRead', { ns: 'chat', access: windowsSandbox.systemRead }))).toBeVisible();
    expect(screen.getByText(i18n.t('native.commandSandboxTemporary', { ns: 'chat', temporary: windowsSandbox.temporary }))).toBeVisible();
    expect(screen.getByText(i18n.t('native.commandSandboxLimits', { ns: 'chat', limits: windowsSandbox.limits }))).toBeVisible();
    expect(screen.getByText(i18n.t('native.commandSandboxGitWorktree', { ns: 'chat', note: windowsSandbox.gitWorktree }))).toBeVisible();
    expect(screen.getByText(i18n.t('native.commandEnvironment', { ns: 'chat', names: 'CARGO_HOME' }))).toBeVisible();
    expect(screen.queryByText(i18n.t('native.commandUnsandboxed', { ns: 'chat' }))).not.toBeInTheDocument();
    // The policy is a requirement, not proof of a running sandbox.
    expect(screen.queryByText(/sandbox is (active|running)/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/succeeded/i)).not.toBeInTheDocument();
  });

  it('does not claim a required Windows policy when the payload contradicts the sandbox mode', () => {
    render(<NativePermissionPreview preview={{ ...command, sandbox: { ...windowsSandbox, network: 'allowed' } }} />);
    expect(screen.getByText(i18n.t('native.commandSandboxIncomplete', { ns: 'chat' }))).toBeVisible();
    expect(screen.queryByText(i18n.t('native.commandSandboxRequired', { ns: 'chat' }))).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('native.commandSandboxNetworkDenied', { ns: 'chat' }))).not.toBeInTheDocument();
  });

  it.each([
    ['mode only', { mode: 'windows-appcontainer' }],
    ['missing network', { ...windowsSandbox, network: undefined }],
    ['non-string network', { ...windowsSandbox, network: true }],
    ['malformed write roots', { ...windowsSandbox, readWrite: 'the whole file system' }],
    ['empty write roots', { ...windowsSandbox, readWrite: [] }],
    ['non-string write root', { ...windowsSandbox, readWrite: ['C:/work', 7] }],
    ['missing limits', { ...windowsSandbox, limits: undefined }],
  ])('shows the incomplete sandbox warning for a Windows mode payload with %s', (_label, sandbox) => {
    render(<NativePermissionPreview preview={{ ...command, sandbox }} />);
    expect(screen.getByText(i18n.t('native.commandSandboxIncomplete', { ns: 'chat' }))).toBeVisible();
    expect(screen.queryByText(i18n.t('native.commandSandboxRequired', { ns: 'chat' }))).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('native.commandSandboxNetworkDenied', { ns: 'chat' }))).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('native.commandSandboxWriteRoots', { ns: 'chat' }))).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('native.commandUnsandboxed', { ns: 'chat' }))).not.toBeInTheDocument();
  });

  it.each([
    ['missing', undefined],
    ['legacy', 'unavailable'],
    ['unknown mode', { mode: 'unix-bwrap', network: 'denied', readWrite: ['/w'] }],
    ['non-object mode', 'windows-appcontainer'],
  ])('keeps the conservative unsandboxed warning for a %s sandbox', (_label, sandbox) => {
    render(<NativePermissionPreview preview={{ ...command, sandbox }} />);
    expect(screen.getByText(i18n.t('native.commandUnsandboxed', { ns: 'chat' }))).toBeVisible();
    expect(screen.queryByText(i18n.t('native.commandSandboxIncomplete', { ns: 'chat' }))).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('native.commandSandboxRequired', { ns: 'chat' }))).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('native.commandSandboxNetworkDenied', { ns: 'chat' }))).not.toBeInTheDocument();
  });

  it('says the sandbox was turned off in Settings when the preview mode is off', () => {
    const off = { mode: 'off', network: 'not isolated', readWrite: 'the whole file system', readExecute: [] };
    render(<NativePermissionPreview preview={{ ...command, sandbox: off }} />);
    expect(screen.getByText(i18n.t('native.commandSandboxOff', { ns: 'chat' }))).toBeVisible();
    expect(screen.queryByText(i18n.t('native.commandUnsandboxed', { ns: 'chat' }))).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('native.commandSandboxIncomplete', { ns: 'chat' }))).not.toBeInTheDocument();
    expect(screen.queryByText(i18n.t('native.commandSandboxWriteRoots', { ns: 'chat' }))).not.toBeInTheDocument();
  });
});
