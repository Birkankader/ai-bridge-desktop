import { useTranslation } from '@/i18n';
import type { TFunction } from 'i18next';
import { buildDiffCards, diffOfTexts } from '@/components/ReviewSheet/diffRows';
import { nativePatchFiles } from '@/pages/ChatPage/changes/sessionChanges';
import { DiffCards } from '@/components/ReviewSheet/DiffCards';
import { displayPath, displayWorkingDir, formatDuration } from '@/utils/displayPath';
import { escapeHiddenChars } from '@/utils/hiddenChars';
import { VisibleText } from './HiddenChars';
import { WebSearchPreview } from './WebSearchPreview';

/**
 * The sandbox policy a command approval states, when the payload is one.
 *
 * It describes what the launch path requires, not a sandbox that is running: the
 * command has not started yet. Only the complete supported policy is rendered; a
 * payload without the Windows mode is unsandboxed, and a Windows mode whose
 * required fields are missing or malformed is reported as incomplete rather than
 * filled in with guesses.
 */
/**
 * The warning of a command card with no complete Windows policy: an incomplete
 * one, the sandbox the user turned off in Settings (mode `off`), or no sandbox
 * on this platform.
 */
export function unsandboxedWarning(value: unknown) {
  if (windowsSandbox(value)?.kind === 'incomplete') return 'native.commandSandboxIncomplete' as const;
  const mode = value && typeof value === 'object' ? (value as Record<string, unknown>).mode : undefined;
  return mode === 'off' ? 'native.commandSandboxOff' as const : 'native.commandUnsandboxed' as const;
}

export function windowsSandbox(value: unknown) {
  if (!value || typeof value !== 'object') return null;
  const policy = value as Record<string, unknown>;
  if (policy.mode !== 'windows-appcontainer') return null;
  const paths = (field: unknown) => Array.isArray(field) && field.every((path) => typeof path === 'string' && path !== '')
    ? field as string[]
    : null;
  const text = (field: unknown) => typeof field === 'string' && field !== '' ? field : null;
  const readWrite = paths(policy.readWrite);
  const readExecute = paths(policy.readExecute);
  const systemRead = text(policy.systemRead);
  const temporary = text(policy.temporary);
  const limits = text(policy.limits);
  const gitWorktree = policy.gitWorktree === null ? null : text(policy.gitWorktree);
  const networkDenied = policy.network === 'denied';
  if (
    !networkDenied || readWrite === null || readWrite.length === 0
    || readExecute === null || systemRead === null || temporary === null || limits === null
    || (policy.gitWorktree !== null && gitWorktree === null)
  ) {
    return { kind: 'incomplete' as const };
  }
  return { kind: 'required' as const, readWrite, readExecute, systemRead, temporary, limits, gitWorktree };
}

/**
 * The shell a command approval runs in, as a word rather than a path: the card
 * says "PowerShell", and the technical details keep the executable.
 */
function shellName(shell: string, t: TFunction): string {
  const file = shell.replace(/\\/g, '/').split('/').pop() ?? '';
  const name = file.replace(/\.exe$/i, '').toLowerCase();
  if (name === 'powershell' || name === 'pwsh') return t('native.shellPowerShell');
  if (name === 'cmd') return t('native.shellCmd');
  return name || shell;
}

/** The exact approved proposal, including the command's shell and working directory. */
export function NativePermissionPreview({ preview, workingDirectory, homeDirectory, networkAllowed = false, showSafetyWarning = true }: {
  preview: unknown;
  /** Project directory used to shorten command paths. */
  workingDirectory?: string | null;
  /** For `~`-style display of a directory outside the project. */
  homeDirectory?: string | null;
  /** The command card's network switch state; the payload still describes the sandbox without it. */
  networkAllowed?: boolean;
  /**
   * Whether this component draws the unsandboxed/incomplete warning itself. The command card
   * renders that warning in its fixed area instead (via CommandApprovalExtras), so it cannot
   * scroll out of view; direct callers keep it here.
   */
  showSafetyWarning?: boolean;
}) {
  const { t } = useTranslation('chat');
  const proposal = preview && typeof preview === 'object' ? preview as Record<string, unknown> : {};
  const fileEdit = typeof proposal.before === 'string' && typeof proposal.after === 'string';
  const command = typeof proposal.command === 'string' ? proposal.command : undefined;
  const provider = (proposal.provider && typeof proposal.provider === 'object' ? proposal.provider : {}) as Record<string, unknown>;
  const samplingMessages = Array.isArray(proposal.messages)
    ? proposal.messages as Array<{ role?: unknown; content?: { text?: unknown } }>
    : [];
  const fileBefore = fileEdit ? String(proposal.before) : '';
  const fileAfter = fileEdit ? String(proposal.after) : '';
  const createsFile = proposal.createsFile === true;
  const diff = fileEdit
    ? buildDiffCards(diffOfTexts(String(proposal.path ?? 'file'), createsFile ? '' : fileBefore, fileAfter))
    : [];
  const environment = Array.isArray(proposal.environment) ? proposal.environment.map(String) : [];
  const paths = Array.isArray(proposal.paths) ? proposal.paths.map(String) : [];
  const staged = Array.isArray(proposal.staged) ? proposal.staged.map(String) : [];
  const branch = typeof proposal.branch === 'string' ? proposal.branch : '';
  const previousBranch = typeof proposal.previousBranch === 'string' ? proposal.previousBranch : '';
  const message = typeof proposal.message === 'string' ? proposal.message : '';
  const author = proposal.author && typeof proposal.author === 'object' ? proposal.author as Record<string, unknown> : null;
  // Set only when the workspace is a folder of a larger repository: the paths are named from its root.
  const gitRepository = typeof proposal.repository === 'string' ? proposal.repository : '';
  const gitTool = ['git_add', 'git_commit', 'git_create_branch', 'git_switch'].includes(String(proposal.tool));
  const webFetch = proposal.tool === 'web_fetch';
  const webSearch = proposal.tool === 'web_search';
  const memoryTool = proposal.tool === 'set_memory' || proposal.tool === 'delete_memory';
  const memoryText = typeof proposal.text === 'string' ? proposal.text : '';
  const memoryBefore = typeof proposal.before === 'string' ? proposal.before : '';
  const memoryFolders = Array.isArray(proposal.folders) ? proposal.folders.map(String) : [];
  const shared = proposal.sharedWith && typeof proposal.sharedWith === 'object'
    ? proposal.sharedWith as { name?: unknown; paths?: unknown }
    : null;
  const sharedPaths = shared && Array.isArray(shared.paths) ? shared.paths.map(String) : [];
  const sharedPath = sharedPaths[0] ?? '';
  const sandbox = windowsSandbox(proposal.sandbox);
  const cwd = typeof proposal.cwd === 'string' ? proposal.cwd : '';
  const where = escapeHiddenChars(displayWorkingDir(cwd, workingDirectory, homeDirectory) || cwd);
  const timeout = proposal.timeoutMs ? formatDuration(Number(proposal.timeoutMs), {
    minute: minutes => t('native.timeoutMinutes', { value: String(minutes) }),
    second: seconds => t('native.timeoutSeconds', { value: String(seconds) }),
  }) : '';
  const applied = proposal.tool === 'apply_task_result' && Array.isArray(proposal.files)
    ? proposal.files as Array<{ path?: unknown; change?: unknown; beforeText?: unknown; afterText?: unknown; conflict?: unknown }>
    : null;
  const patched = proposal.tool === 'apply_patch' ? nativePatchFiles(proposal) : null;
  return <div className="space-y-2 text-xs">
    {patched && patched.map((file, index) => {
      const path = String(file.path ?? '');
      const created = file.createsFile === true;
      const cards = buildDiffCards(diffOfTexts(path, created ? '' : String(file.before ?? ''), String(file.after ?? '')));
      return <div key={`${path}:${index}`} className="space-y-1">
        <p className="break-all font-mono"><VisibleText text={displayPath(path)} /></p>
        {created && <p>{t('native.newFile')}</p>}
        {cards.length > 0 ? <DiffCards cards={cards} numbered /> : <p>{t('native.noTextChange')}</p>}
      </div>;
    })}
    {applied && <>
      {Array.isArray(proposal.tasks) && <p className="break-words">{t('native.applyTask.mergeTasks', {
        tasks: (proposal.tasks as Array<{ taskId?: unknown; title?: unknown }>).map(task => String(task.title || task.taskId || '')).join(', '),
      })}</p>}
      <p>{t(typeof proposal.mergeId === 'string' ? 'native.applyTask.mergeIntro' : 'native.applyTask.intro', { count: applied.length })}</p>
      {applied.map((file, index) => {
        const path = String(file.path ?? '');
        const shown = typeof file.beforeText === 'string' || typeof file.afterText === 'string';
        return <div key={`${path}:${index}`} className="space-y-1">
          <p className="break-all font-mono"><VisibleText text={displayPath(path)} />{typeof file.change === 'string' ? ` · ${file.change}` : ''}</p>
          {shown
            ? <DiffCards cards={buildDiffCards(diffOfTexts(path, String(file.beforeText ?? ''), String(file.afterText ?? '')))} numbered />
            : <p className="text-text-secondary">{t('native.applyTask.noText')}</p>}
        </div>;
      })}
      {proposal.textOmitted === true && <p className="text-state-warning-fg">{t('native.applyTask.textOmitted')}</p>}
    </>}
    {proposal.tool === 'mcp_sampling' && <>
      <p className="break-all font-medium">{t('native.samplingServer', { server: String(proposal.serverName), revision: String(proposal.configRevision) })}</p>
      <p className="text-state-warning-fg">{t('native.samplingWarning')}</p>
      <p className="break-all font-mono">{t('native.samplingProvider', { protocol: String(provider.protocol), endpoint: String(provider.endpoint), model: String(provider.model) })}</p>
      <p className="break-all font-mono">{String(proposal.transport)} · <VisibleText text={String(proposal.endpointOrCommand)} /></p>
      <p className="break-all">{t('native.samplingContext')} · {t('native.samplingTokens', { count: String(proposal.maxTokens) })}</p>
      {typeof proposal.systemPrompt === 'string' && proposal.systemPrompt !== '' && <details open><summary>{t('native.samplingSystem')}</summary>
        <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2">{proposal.systemPrompt}</pre>
      </details>}
      <details open><summary>{t('native.samplingMessages')}</summary>
        <div className="space-y-1">{samplingMessages.map((message, index) => <div key={index}>
          <p className="font-mono">{String(message.role)}</p>
          <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2">{String(message.content?.text ?? '')}</pre>
        </div>)}</div>
      </details>
    </>}
    {proposal.tool === 'mcp' && <>
      <p className="break-all font-medium">{String(proposal.serverName)} · {String(proposal.originalToolName)}</p>
      <p className="text-state-warning-fg">{t('native.mcpEffects')}</p>
      <p className="break-all font-mono">{String(proposal.transport)} · <VisibleText text={String(proposal.endpointOrCommand)} />{proposal.cwd ? <> · cwd: <VisibleText text={String(proposal.cwd)} /></> : null}</p>
      <p className="break-all">{t('native.mcpVersion', { version: String(proposal.protocolVersion), revision: String(proposal.configRevision) })}</p>
      <details open><summary>{t('native.mcpArguments')}</summary><pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all"><VisibleText text={JSON.stringify(proposal.arguments, null, 2) ?? ""} /></pre></details>
      <details><summary>{t('native.mcpSchema')}</summary><pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all"><VisibleText text={JSON.stringify(proposal.inputSchema, null, 2) ?? ""} /></pre></details>
    </>}
    {proposal.tool === 'mcp_resource' && <>
      <p className="break-all font-medium">{String(proposal.serverName)} · {String(proposal.resourceName)}</p>
      <p className="break-all font-mono"><VisibleText text={String(proposal.uri)} />{proposal.mimeType ? ` · ${String(proposal.mimeType)}` : ''}</p>
      <p className="text-state-warning-fg">{t('native.mcpEffects')}</p>
      <p className="break-all font-mono">{String(proposal.transport)} · <VisibleText text={String(proposal.endpointOrCommand)} />{proposal.cwd ? <> · cwd: <VisibleText text={String(proposal.cwd)} /></> : null}</p>
      <p className="break-all">{t('native.mcpVersion', { version: String(proposal.protocolVersion), revision: String(proposal.configRevision) })}</p>
    </>}
    {proposal.tool === 'atlassian' && <>
      <p className="break-all font-medium">{String(proposal.product)} · <VisibleText text={String(proposal.target ?? '')} /></p>
      <p className="text-state-warning-fg">{t('native.atlassian.sent', { server: String(proposal.server ?? '') })}</p>
      {proposal.everyTime === true && <p className="text-text-secondary">{t('native.atlassian.everyTime')}</p>}
      <details open><summary>{t('native.atlassian.arguments')}</summary><pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all"><VisibleText text={JSON.stringify(proposal.arguments, null, 2) ?? ""} /></pre></details>
    </>}
    {webFetch && <>
      <p className="break-all font-mono" dir="ltr"><VisibleText text={String(proposal.url)} /></p>
      <p className="text-state-warning-fg">{t('native.webFetchUntrusted')}</p>
    </>}
    {webSearch && <WebSearchPreview proposal={proposal} />}
    {memoryTool && <>
      {/* The label follows the language; only the name is isolated left-to-right. */}
      <p className="break-all font-mono">{t('native.memory.key', { key: `\u2066${escapeHiddenChars(String(proposal.key ?? ''))}\u2069` })}</p>
      {/* Where it goes: every chat, or the memory of the named projects. An older record has no scope. */}
      {(proposal.scope === 'global' || proposal.scope === 'project') && <p data-memory-where className="text-text-secondary">
        {proposal.scope === 'project'
          ? t('native.memory.whereProject', { projects: memoryFolders.map(name => `\u2068${escapeHiddenChars(name)}\u2069`).join(', ') })
          : t('native.memory.whereGlobal')}
        {(proposal.type === 'rule' || proposal.type === 'lesson') && ` \u00b7 ${t(proposal.type === 'rule' ? 'native.memory.rule' : 'native.memory.note')}`}
      </p>}
      {/* The write identity belongs to another project: say what this answer shares. */}
      {shared && <p data-memory-shared className="text-state-warning-fg">
        {sharedPath !== ''
          ? t('native.memory.sharedWith', {
            name: `\u2068${escapeHiddenChars(String(shared.name ?? ''))}\u2069`,
            path: `\u2068${escapeHiddenChars(sharedPath)}\u2069`,
          })
          : t('native.memory.sharedWithUnknown')}
      </p>}
      {proposal.tool === 'set_memory'
        ? <pre data-memory-text className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded border border-border-subtle bg-surface-hover p-2"><VisibleText text={memoryText} /></pre>
        : null}
      {memoryBefore !== '' && <>
        <p className="text-text-secondary">{t(proposal.tool === 'set_memory' ? 'native.memory.replaces' : 'native.memory.removes')}</p>
        <pre data-memory-before className="max-h-32 overflow-auto whitespace-pre-wrap break-words rounded border border-border-subtle bg-surface-hover p-2 text-text-secondary"><VisibleText text={memoryBefore} /></pre>
      </>}
      {proposal.tool === 'set_memory' && <p className="text-state-warning-fg">{t(proposal.scope === 'project' ? 'native.memory.warningProject' : 'native.memory.warning')}</p>}
      {typeof proposal.entries === 'number' && typeof proposal.bytes === 'number'
        && <p className="text-text-secondary">{t('native.memory.size', { entries: proposal.entries, bytes: proposal.bytes })}</p>}
    </>}
    {gitTool && <>
      {gitRepository && <p data-git-repository className="break-all text-text-secondary">{t('native.gitRepository', { path: `⁨${escapeHiddenChars(gitRepository)}⁩` })}</p>}
      {proposal.tool === 'git_add' && <>
        <p>{t('native.gitPaths')}</p>
        {paths.map((path) => <p key={path} className="break-all font-mono" dir="ltr"><VisibleText text={path} /></p>)}
      </>}
      {proposal.tool === 'git_commit' && <>
        <p>{t('native.gitCommitMessage')}</p>
        <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2 font-mono" dir="ltr"><VisibleText text={message} /></pre>
        {author && <p className="break-all" dir="ltr">{t('native.gitAuthor', { name: String(author.name ?? ''), email: String(author.email ?? '') })}</p>}
        <p>{t('native.gitStaged')}</p>
        {staged.map((path) => <p key={path} className="break-all font-mono" dir="ltr"><VisibleText text={path} /></p>)}
        <p className="text-state-warning-fg">{t('native.gitHooksDisabled')}</p>
        <p className="text-text-secondary">{t('native.gitUnsigned')}</p>
      </>}
      {(proposal.tool === 'git_create_branch' || proposal.tool === 'git_switch') && <>
        <p className="break-all font-mono" dir="ltr">{t('native.gitBranch', { branch: escapeHiddenChars(branch) })}</p>
        {previousBranch && <p className="break-all text-text-secondary" dir="ltr">{t('native.gitPreviousBranch', { branch: escapeHiddenChars(previousBranch) })}</p>}
        {proposal.tool === 'git_switch' && <p>{t('native.gitSwitchClean')}</p>}
      </>}
      <p className="text-text-secondary">{t('native.gitNoPush')}</p>
    </>}
    {fileEdit && <>
      <p className="break-all font-mono"><VisibleText text={displayPath(String(proposal.path ?? ''))} /></p>
      {createsFile && <p>{t('native.newFile')}</p>}
      {diff.length > 0
        ? <DiffCards cards={diff} numbered />
        : <p>{t('native.noTextChange')}</p>}
    </>}
    {command && <>
      {/* One quiet line: which shell, where, and how long. The exact executable,
          the whole directory and the timeout in milliseconds stay under
          "Technical details". */}
      <pre data-command-text dir="ltr" className="max-h-72 overflow-auto whitespace-pre-wrap break-all rounded-lg p-3 font-mono"><VisibleText text={command} /></pre>
      <p className="m-0 break-words text-body-sm leading-normal text-text-secondary" dir="auto">
        {[shellName(String(proposal.shell ?? ''), t), where, timeout].filter(Boolean).join(' · ')}
      </p>
      {proposal.keepsRunning === true && <p className="text-state-warning-fg">{t('processes.keepsRunning')}</p>}
      {environment.length > 0 && <p className="break-all">{t('native.commandEnvironment', { names: escapeHiddenChars(environment.join(', ')) })}</p>}
      {/* The sandbox policy in one line, because it is one decision; the exact
          policy stays one click away instead of pushing the answers off screen. */}
      {sandbox?.kind === 'required' && <details data-sandbox-details>
        <summary className="cursor-pointer rounded border border-border-subtle bg-surface-hover px-2 py-1 text-text-secondary">
          {t(networkAllowed
            ? 'native.commandSandboxSummaryNetwork'
            : 'native.commandSandboxSummary')}
        </summary>
        <div className="mt-2 space-y-1">
          <p className="text-state-warning-fg">{t('native.commandSandboxRequired')}</p>
          <p>{t(networkAllowed
            ? 'native.commandSandboxNetworkAllowed'
            : 'native.commandSandboxNetworkDenied')}</p>
          <p>{t('native.commandSandboxWriteRoots')}</p>
          {sandbox.readWrite.map((path) => <p key={path} className="break-all font-mono">{displayPath(path)}</p>)}
          {sandbox.readExecute.length > 0 && <>
            <p>{t('native.commandSandboxReadExecute')}</p>
            {sandbox.readExecute.map((path) => <p key={path} className="break-all font-mono">{displayPath(path)}</p>)}
          </>}
          <p>{t('native.commandSandboxSystemRead', { access: sandbox.systemRead })}</p>
          <p className="break-all">{t('native.commandSandboxTemporary', { temporary: sandbox.temporary })}</p>
          <p>{t('native.commandSandboxLimits', { limits: sandbox.limits })}</p>
          {sandbox.gitWorktree && <p className="text-state-warning-fg">{t('native.commandSandboxGitWorktree', { note: sandbox.gitWorktree })}</p>}
        </div>
      </details>}
      {showSafetyWarning && sandbox?.kind !== 'required' && <p className="text-state-warning-fg">
        {t(unsandboxedWarning(proposal.sandbox))}
      </p>}
    </>}
    <details data-technical-details><summary>{t('native.technicalDetails')}</summary>
      {typeof proposal.tool === 'string' && <p className="mt-1 font-mono text-xs text-text-secondary">{proposal.tool}</p>}
      <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2"><VisibleText text={JSON.stringify(preview, null, 2) ?? ""} /></pre>
    </details>
  </div>;
}
