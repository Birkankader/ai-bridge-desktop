import { useCallback, useMemo, useState } from 'react';
import type { TFunction } from 'i18next';
import { CommandLineIcon, DocumentTextIcon, GlobeAltIcon, PencilSquareIcon, PuzzlePieceIcon, WrenchIcon } from '@heroicons/react/24/outline';
import { ApprovalPanel } from './ApprovalPanel';
import { OptionItem } from './ApprovalPanel/OptionButton';
import { TitleWithFileLink } from './PermissionBanner/TitleWithFileLink';
import { NativePermissionPreview, windowsSandbox } from './PermissionBanner/NativePermissionPreview';
import { CommandApprovalExtras } from './PermissionBanner/CommandApprovalExtras';
import { RuleEditor, isPlainRulePrefix } from './PermissionBanner/RuleEditor';
import { HiddenCharsWarning, VisibleText } from './PermissionBanner/HiddenChars';
import { approvalTexts, escapeHiddenChars, hasHiddenChars } from '@/utils/hiddenChars';
import { useChatStreamContext } from '../../contexts/ChatStreamContext';
import { useOpenDiffReview } from '../../hooks/useOpenDiffReview';
import { useAutoOpenDiffReview } from '../../hooks/useAutoOpenDiffReview';
import { PendingPermission } from '../../hooks/usePendingPermissions';
import type { PermissionAnswerOptions } from '../../hooks/usePendingToolRequests';
import { parseWorkflowName } from '@/utils/workflowName';
import { humanizeMcpToolName, mcpToolSessionScopeLabel } from './message-renderers/ToolRenderers/Mcp/humanize';
import { useTranslation } from '@/i18n';
import { useRemoteContentHidden } from '@/api/bridge/remoteContent';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';
import { FILE_EDIT_TOOLS } from '@/shared';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { ProjectTag } from '@/components/Workspaces/ProjectTag';
import { placeOfToolUse, type ToolPlace } from '@/workspaces/toolPlace';
import { basenameOf, directoryHint, projectRelativePath } from './message-renderers/stepSummary';

interface Props {
  permission: PendingPermission;
  /** The request comes from a child chat: what it allows lasts for that task, and it takes no rule. */
  inChildChat?: boolean;
  onApprove: (options?: PermissionAnswerOptions) => void | Promise<boolean>;
  onApproveForSession: (options?: PermissionAnswerOptions) => void | Promise<boolean>;
  /** "Allow in every chat" / "Allow from now on": keeps the exact identity this card shows. */
  onApproveEveryChat?: (options?: PermissionAnswerOptions) => void | Promise<boolean>;
  /** The explicit "always allow starting with …" answer, with the exact prefix and scope. */
  onApproveWithRule?: (prefix: string, scope: 'chat' | 'all') => void | Promise<boolean>;
  onDeny: (reason?: string) => Promise<boolean> | void;
}

/** What each numbered answer does. Kept beside the label so neither can drift. */
type Answer = 'approve' | 'session' | 'always' | 'rule' | 'deny';

/** What a Jira or Bitbucket change card can be titled. */
const ATLASSIAN_OPERATIONS = ['create', 'update', 'delete', 'transition', 'merge', 'decline', 'review'] as const;

/** How the user's tool approval settings change this card (`approvalMode` of its preview). */
type ApprovalMode = 'ask' | 'chat' | 'always';
const APPROVAL_MODES: readonly string[] = ['ask', 'chat', 'always'];

/**
 * Stands in for the file name while the title's shape is worked out. Not a
 * string any translation would contain, so finding it locates the slot exactly.
 */
const FILE_MARKER = '\u0000file\u0000';

/**
 * Which title to show, kept as (key, file) rather than a finished sentence so
 * the file name can be rendered as a link to the review diff. `file` is empty
 * for the tools that name no file.
 */
interface TitleParts {
  key: string;
  /** Interpolations the title needs besides the file name. */
  values: Record<string, string>;
  /** The linkable file name, or empty when this title names no file. */
  file: string;
  /** The path as the tool named it: the tooltip behind the short name. */
  fullPath: string;
}

/**
 * The wording for "yes, and stop asking this session".
 *
 * Every file-editing tool reads the SAME label, because answering it grants the
 * whole edit family rather than the one tool that happened to ask
 * (buildSessionPermissionUpdate). A label naming only Write while the rule also
 * covers Edit would promise less than it does.
 *
 * It also has to stay one fixed phrase because other surfaces point at it by
 * name: the review sheet says where "allow all edits this session" lives,
 * and a reader who then finds "allow all writes this session" on screen has
 * been sent to something they cannot recognise.
 */
function getSessionLabel(t: TFunction, toolName: string): string {
  if ((FILE_EDIT_TOOLS as readonly string[]).includes(toolName)) {
    return t('permissionBanner.sessionLabel.edit');
  }
  switch (toolName) {
    case 'Bash':
      return t('permissionBanner.sessionLabel.bash');
    case 'Delete':
      return t('permissionBanner.sessionLabel.delete');
    case 'Read':
      return t('permissionBanner.sessionLabel.read');
    case 'Workflow':
      return t('permissionBanner.sessionLabel.workflow');
    default:
      if (toolName.startsWith('mcp__')) {
        return t('permissionBanner.sessionLabel.mcp', { scope: mcpToolSessionScopeLabel(toolName) });
      }
      return t('permissionBanner.sessionLabel.default', { tool: toolName });
  }
}

/**
 * Which title to show for this tool.
 *
 * Reported as (key, interpolation, file) rather than a finished sentence so the
 * file name can be rendered as a link to the review diff. `file` is empty for
 * the tools that name none, and those render as plain text.
 *
 * MCP tools own their humanized title and must NOT go through the file-path
 * logic: their inputs are arbitrary per-tool schemas and some reuse `path` for
 * a non-string value (e.g. xdebug_get_value_by_path sends
 * `path: ["greeter","name"]`), which would crash basename() and take down the
 * whole chat. The file logic is only valid for the built-in tools.
 */
function titleParts(toolName: string, input: Record<string, unknown>, workingDirectory?: string | null): TitleParts {
  if (toolName.startsWith('mcp__')) {
    return {
      key: 'permissionBanner.allowMcpTool',
      values: { tool: humanizeMcpToolName(toolName) },
      file: '',
      fullPath: '',
    };
  }

  const filePath = (input.file_path as string) || (input.notebook_path as string) || (input.path as string) || '';
  // The name alone, whichever separator the path uses: a Windows absolute path
  // is a screenful of directories, and the title is the file.
  const file = typeof filePath === 'string' && filePath ? basenameOf(filePath) : '';
  const fullPath = file ? filePath : '';
  // The native tool that speaks of a file names it relative to the project, the
  // way its row does; the whole path stays behind the link's tooltip.
  const nativeFile = file ? projectRelativePath(filePath, workingDirectory) : '';
  const withFile = (yes: string, no: string, shown = file): TitleParts =>
    file ? { key: yes, values: { file: shown }, file: shown, fullPath } : { key: no, values: {}, file: '', fullPath: '' };

  switch (toolName) {
    case 'Edit':
      return withFile('permissionBanner.editWithFile', 'permissionBanner.editNoFile');
    case 'Write':
      return withFile('permissionBanner.writeWithFile', 'permissionBanner.writeNoFile');
    case 'Delete':
      return withFile('permissionBanner.deleteWithFile', 'permissionBanner.deleteNoFile');
    case 'Read':
      return withFile('permissionBanner.readWithFile', 'permissionBanner.readNoFile');
    case 'NotebookEdit':
      return withFile(
        'permissionBanner.editNotebookWithFile',
        'permissionBanner.editNotebookNoFile',
      );
    // Native file edits name the file itself, not a tool: "Edit src/math.js?".
    case 'edit_file':
      return withFile('permissionBanner.editNativeWithFile', 'permissionBanner.editNoFile', nativeFile);
    case 'write_file':
      return withFile('permissionBanner.writeWithFile', 'permissionBanner.writeNoFile', nativeFile);
    case 'read_file':
      return withFile('permissionBanner.readWithFile', 'permissionBanner.readNoFile', nativeFile);
    case 'git_add':
      return { key: 'permissionBanner.stageFiles', values: {}, file: '', fullPath: '' };
    case 'git_commit':
      return { key: 'permissionBanner.commitFiles', values: {}, file: '', fullPath: '' };
    case 'git_create_branch':
      return { key: 'permissionBanner.createBranch', values: {}, file: '', fullPath: '' };
    case 'git_switch':
      return { key: 'permissionBanner.switchBranch', values: {}, file: '', fullPath: '' };
    // Memory reaches every new chat, so its card has no "for this chat" answer (see sessionGrantEligible).
    case 'set_memory':
      return { key: 'permissionBanner.saveMemory', values: {}, file: '', fullPath: '' };
    case 'delete_memory':
      return { key: 'permissionBanner.deleteMemory', values: {}, file: '', fullPath: '' };
    case 'Bash':
    case 'run_command':
    case 'PowerShell':
      return { key: 'permissionBanner.runCommand', values: {}, file: '', fullPath: '' };
    case 'start_process':
      return { key: 'processes.startProcessTitle', values: {}, file: '', fullPath: '' };
    case 'web_fetch':
      return { key: 'permissionBanner.fetchUrl', values: { url: String(input.url ?? '') }, file: '', fullPath: '' };
    case 'Workflow':
      return {
        key: 'permissionBanner.allowWorkflow',
        values: { name: parseWorkflowName(input) },
        file: '',
        fullPath: '',
      };
    default:
      return { key: 'permissionBanner.allowTool', values: { tool: toolName }, file: '', fullPath: '' };
  }
}

/** The glyph for what is being asked: a command, a file, an extension tool. */
function iconFor(toolName: string) {
  if (['Bash', 'PowerShell', 'run_command', 'start_process'].includes(toolName)) return <CommandLineIcon />;
  if (toolName === 'web_fetch' || toolName === 'web_search') return <GlobeAltIcon />;
  if (toolName.startsWith('mcp__')) return <PuzzlePieceIcon />;
  if (toolName === 'Read') return <DocumentTextIcon />;
  if ((FILE_EDIT_TOOLS as readonly string[]).includes(toolName) || toolName === 'Delete') return <PencilSquareIcon />;
  return <WrenchIcon />;
}

/**
 * The thing the question is about, shown where it is read before answering: the
 * command a shell tool will run. A file tool shows nothing here: the title names
 * the file and the line under it says where it lives, so a block that repeats
 * the whole path would only say it a third time. Tools whose input says nothing
 * worth showing (MCP calls, workflows) get none.
 */
function previewFor(toolName: string, input: Record<string, unknown>): { label: string; text: string } | null {
  const command = typeof input.command === 'string' ? input.command : '';
  if ((toolName === 'Bash' || toolName === 'PowerShell') && command) return { label: toolName, text: command };
  return null;
}

/**
 * Where the request acts, drawn where it is read before answering (board 2D): a
 * shell command shows the short command, the project it runs in, and the whole
 * command under it when a leading `cd` was folded into that project; a file tool
 * shows the project holding the file. Only in a workspace.
 */
function PlaceRow({ place, toolName, command }: { place: ToolPlace; toolName: string; command: string }) {
  const { t } = useTranslation('workspaces');
  const isShell = toolName === 'Bash' || toolName === 'PowerShell';
  const where = place.project
    ? <ProjectTag name={place.project.name} colorIndex={place.project.colorIndex} title={place.project.path} />
    : place.dir
      ? <code dir="ltr" className="max-w-[16rem] truncate font-mono text-label" title={escapeHiddenChars(place.dir)}><VisibleText text={place.dir} /></code>
      : null;

  if (!isShell) {
    if (!place.project) return null;
    return (
      <div data-permission-place className="flex items-center gap-2 text-body-sm text-text-secondary">
        <span>{t('permission.fileIn')}</span>
        {where}
      </div>
    );
  }

  return (
    <div data-permission-place className="overflow-hidden rounded-lg border border-border-subtle bg-surface-hover">
      <div className="flex items-start gap-3 px-3 py-2.5">
        <span className="shrink-0 pt-px font-sans text-label font-semibold leading-[1.6] text-text-secondary">{toolName}</span>
        <pre dir="ltr" className="m-0 max-h-40 min-w-0 flex-1 overflow-auto whitespace-pre-wrap break-all font-mono text-title text-text-primary">
          <VisibleText text={place.hadCd ? place.shortCommand : command} />
        </pre>
        {where && (
          <span className="flex shrink-0 items-center gap-2 text-body-sm text-text-secondary">
            <span>{t('permission.runsIn')}</span>
            {where}
          </span>
        )}
      </div>
      {place.hadCd && (
        <pre dir="ltr" className="m-0 max-h-32 overflow-auto whitespace-pre-wrap break-all border-t border-border-subtle px-3 py-2 font-mono text-label text-text-secondary">
          {t('permission.fullCommand')}: <VisibleText text={command} />
        </pre>
      )}
    </div>
  );
}

export function PermissionBanner(props: Props) {
  const { permission, inChildChat = false, onApprove, onApproveForSession, onApproveEveryChat, onApproveWithRule, onDeny } = props;
  const { stop } = useChatStreamContext();
  const openDiffReview = useOpenDiffReview();
  const { t } = useTranslation('chat');
  const contentHidden = useRemoteContentHidden();
  const agent = agentName(useChatHarness());
  // Network is one command's extra reach, and a prefix rule is one command's remembered word
  // prefix. Both start off and neither ever widens the other.
  const [network, setNetwork] = useState(false);
  const [ruleOpen, setRuleOpen] = useState(false);
  const [rulePrefix, setRulePrefix] = useState('');
  const [ruleScope, setRuleScope] = useState<'chat' | 'all'>('chat');
  const [ruleError, setRuleError] = useState('');
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  // The shell already holds the home directory (for the rail's `~` hints); a
  // command running outside the project is shown the same way here.
  const homeDirectory = useAppShellOrNull()?.projects.homeDir ?? null;
  const nativeProposal = permission.nativePreview && typeof permission.nativePreview === 'object' ? permission.nativePreview as Record<string, unknown> : null;
  const nativeMcp = !!permission.runId && nativeProposal?.tool === 'mcp';
  const nativeSampling = !!permission.runId && nativeProposal?.tool === 'mcp_sampling';
  const nativeResource = !!permission.runId && nativeProposal?.tool === 'mcp_resource';
  const nativeMcpTitle = nativeMcp ? t('native.mcpAllow', { server: String(nativeProposal.serverName), tool: String(nativeProposal.originalToolName) }) : undefined;
  const nativeSamplingTitle = nativeSampling ? t('native.samplingAllow', {
    server: String(nativeProposal.serverName),
    model: String((nativeProposal.provider as Record<string, unknown> | undefined)?.model ?? ''),
  }) : undefined;
  // A resource read asks for one resource of one server, not for a tool.
  const nativeResourceTitle = nativeResource ? t('native.resourceAllow', {
    server: String(nativeProposal.serverName),
    resource: String(nativeProposal.resourceName),
  }) : undefined;
  // The exact query leaves the machine for the provider named here, so the title says both.
  const nativeSearchTitle = !!permission.runId && nativeProposal?.tool === 'web_search'
    ? typeof nativeProposal.fallback === 'string' && nativeProposal.fallback
      ? t('permissionBanner.searchWebFallback', { provider: String(nativeProposal.provider ?? ''), fallback: nativeProposal.fallback })
      : t('permissionBanner.searchWeb', { provider: String(nativeProposal.provider ?? '') })
    : undefined;
  const nativeApplyTitle = !!permission.runId && nativeProposal?.tool === 'apply_task_result'
    ? typeof nativeProposal.mergeId === 'string'
      ? t('native.applyTask.mergeTitle')
      : t('native.applyTask.title', { task: String(nativeProposal.title ?? '') })
    : undefined;
  const nativePatchTitle = !!permission.runId && nativeProposal?.tool === 'apply_patch' && Array.isArray(nativeProposal.files)
    ? t('native.applyPatch.title', { count: nativeProposal.files.length })
    : undefined;
  // A change of Jira or Bitbucket names what it does and to what.
  const atlassianChange = !!permission.runId && nativeProposal?.tool === 'atlassian';
  const atlassianOperation = ATLASSIAN_OPERATIONS.find(operation => operation === nativeProposal?.operation);
  const nativeAtlassianTitle = atlassianChange && atlassianOperation
    ? t(`native.atlassian.${atlassianOperation}`, {
      product: String(nativeProposal.product ?? ''),
      target: String(nativeProposal.target ?? ''),
    })
    : undefined;
  const nativeTitle = nativeSamplingTitle ?? nativeMcpTitle ?? nativeResourceTitle ?? nativeSearchTitle ?? nativeApplyTitle ?? nativePatchTitle ?? nativeAtlassianTitle;
  const chatWorkspace = useChatWorkspace();
  // In a workspace the card says which project the request acts in.
  const place = useMemo(
    () => chatWorkspace && chatWorkspace.projects.length > 1
      ? placeOfToolUse(permission.toolName, permission.input, chatWorkspace.projects)
      : null,
    [chatWorkspace, permission.toolName, permission.input],
  );

  // Every name in the title and under it is written with its hidden characters visible.
  const parts = useMemo(() => {
    const shown = titleParts(permission.toolName, permission.input, place?.project?.path ?? workingDirectory);
    return {
      ...shown,
      file: escapeHiddenChars(shown.file),
      fullPath: escapeHiddenChars(shown.fullPath),
      values: Object.fromEntries(Object.entries(shown.values).map(([key, value]) => [key, escapeHiddenChars(value)])),
    };
  }, [permission.toolName, permission.input, place, workingDirectory]);
  const hiddenCharTexts = useMemo(
    () => approvalTexts(permission.input, permission.nativePreview),
    [permission.input, permission.nativePreview],
  );

  const openDiff = useCallback(() => {
    // Looking at the change is not answering the question: the request stays
    // open and the turn keeps running.
    void openDiffReview(permission.toolUseId)
      .catch((error) => console.error('[PermissionBanner] Failed to open the diff review', error));
  }, [openDiffReview, permission.toolUseId]);

  // Shown without being asked for. The file link below stays: it is how the
  // review is reached again after being closed.
  useAutoOpenDiffReview(permission.runId ? undefined : permission.toolUseId);

  /**
   * The file name links to the review, which the user may have closed while its
   * question is still up. The only reason to fall back to plain text is a prompt
   * with no file in it.
   */
  const title = useMemo(() => {
    if (!parts.file) return t(parts.key, { ...parts.values, file: parts.file });
    // Translate a second time with a marker in the file's place, so the link
    // lands exactly where this language puts the name — rather than searching
    // the sentence for the name, which could also match the words around it.
    const marked = t(parts.key, { ...parts.values, file: FILE_MARKER });
    return (
      <TitleWithFileLink template={marked} marker={FILE_MARKER} file={parts.file} fileTitle={parts.fullPath} onOpen={openDiff} />
    );
  }, [t, parts, openDiff]);

  const isWorkflow = permission.toolName === 'Workflow';
  const isShell = permission.toolName === 'Bash' || permission.toolName === 'PowerShell';
  const isCommand = isShell || (!!permission.runId && (permission.toolName === 'run_command' || permission.toolName === 'start_process'));
  // A workflow's description, or the line a shell command was given to say why it runs.
  const described = (isWorkflow || isCommand) && typeof permission.input.description === 'string' ? escapeHiddenChars(permission.input.description) : undefined;
  // For a file tool: where the file lives, short (the project-relative directory,
  // or the last directories of a path outside it). The whole path is the tooltip.
  const where = parts.fullPath ? directoryHint(parts.fullPath, place?.project?.path ?? workingDirectory) : '';
  const subtitle = described || where || undefined;
  const preview = useMemo(() => previewFor(permission.toolName, permission.input), [permission.toolName, permission.input]);
  const placeRow = place && (place.project || place.hadCd)
    ? <PlaceRow place={place} toolName={permission.toolName} command={preview?.text ?? ''} />
    : null;
  const notice = isWorkflow ? t('permissionBanner.workflowNotice') : undefined;

  const sessionGrantEligible = !!permission.runId && (
    permission.toolName === 'edit_file' || permission.toolName === 'write_file' || permission.toolName === 'apply_patch'
    || permission.toolName === 'apply_task_result'
    || permission.toolName === 'run_command' || permission.toolName === 'start_process'
    || permission.toolName === 'read_mcp_resource'
    || permission.toolName === 'web_fetch'
    || permission.toolName === 'web_search'
    || ['git_add', 'git_commit', 'git_create_branch', 'git_switch'].includes(permission.toolName)
    || (permission.toolName.startsWith('mcp_') && permission.toolName !== 'mcp_sampling')
    || (nativeProposal?.tool === 'atlassian' && nativeProposal.everyTime !== true));
  // A lasting answer to a search covers every service the card names, not only the first one asked.
  const severalSearchServices = Array.isArray(nativeProposal?.services) && nativeProposal.services.length > 1;
  const sessionGrantLabel = inChildChat ? t('native.allowForTask')
    : permission.toolName === 'edit_file' || permission.toolName === 'write_file' || permission.toolName === 'apply_patch' || permission.toolName === 'apply_task_result'
    ? t('native.allowSessionEdits')
    : permission.toolName === 'run_command' || permission.toolName === 'start_process' ? t('native.allowSessionCommand')
    : permission.toolName === 'read_mcp_resource' ? t('native.allowSessionResource')
    : permission.toolName === 'web_fetch' ? t('native.allowSessionDomain', { host: String(nativeProposal?.host ?? '') })
    : permission.toolName === 'web_search' ? severalSearchServices ? t('native.allowSessionWebSearchSeveral')
      : t('native.allowSessionWebSearch', { provider: String(nativeProposal?.provider ?? '') })
    : ['git_add', 'git_commit', 'git_create_branch', 'git_switch'].includes(permission.toolName) ? t('native.allowSessionGit')
    : nativeProposal?.tool === 'atlassian' ? t('native.atlassian.allowSession', { product: String(nativeProposal.product ?? '') })
    : t('native.allowSessionMcp');
  // A prefix rule is offered only for a native command the core judged a single simple command.
  // A background process never offers one: it outlives the turn, which a command rule does not cover.
  // Nor is one offered for a prefix with hidden characters: the rule would outlive this warning.
  const proposedRule = !inChildChat && permission.runId && permission.toolName === 'run_command'
    && typeof nativeProposal?.rulePrefix === 'string' && !hasHiddenChars(nativeProposal.rulePrefix) ? nativeProposal.rulePrefix : '';
  // The network checkbox exists only where a complete Windows sandbox policy would deny network.
  const networkEditable = !!permission.runId && (permission.toolName === 'run_command' || permission.toolName === 'start_process')
    && windowsSandbox(nativeProposal?.sandbox)?.kind === 'required';
  // Rules never carry network: while network is granted, the rule answer is not offered.
  const ruleEligible = !!proposedRule && !network;
  // What the user's settings say about this kind of tool. A mode the card cannot honour (an `always`
  // card that offers nothing to keep) reads as "once per chat", as the core does for a child.
  const proposedMode = permission.runId && typeof nativeProposal?.approvalMode === 'string' && APPROVAL_MODES.includes(nativeProposal.approvalMode)
    ? nativeProposal.approvalMode as ApprovalMode : undefined;
  const mayAllowEveryChat = !!permission.runId && !inChildChat && nativeProposal?.mayAllowEveryChat === true && !!onApproveEveryChat;
  const approvalMode: ApprovalMode | undefined = proposedMode === 'always' && !mayAllowEveryChat ? 'chat' : proposedMode;
  const everyChatLabel = permission.toolName === 'read_mcp_resource' ? t('native.allowEveryChatResource')
    : permission.toolName === 'web_fetch' ? t('native.allowEveryChatDomain', { host: String(nativeProposal?.host ?? '') })
    : permission.toolName === 'web_search' ? severalSearchServices ? t('native.allowEveryChatWebSearchSeveral')
      : t('native.allowEveryChatWebSearch', { provider: String(nativeProposal?.provider ?? '') })
    : t('native.allowEveryChatMcp');
  const modeHint = approvalMode === 'ask' ? t('native.modeHintAsk')
    : approvalMode === 'chat' ? t('native.modeHintChat')
    : approvalMode === 'always' ? t('native.modeHintAlways')
    : undefined;
  const answers: Answer[] = useMemo(() => {
    if (!permission.runId) return ['approve', 'session', 'deny'];
    const rule: Answer[] = ruleEligible ? ['rule'] : [];
    // Once per chat: the one allow button remembers the grant, so there is no separate "once".
    if (approvalMode === 'chat' && sessionGrantEligible) return ['session', ...rule, 'deny'];
    if (approvalMode === 'always') return ['always', ...rule, 'deny'];
    // Ask every time: never offers "for this chat".
    if (approvalMode === 'ask') return ['approve', ...rule, 'deny'];
    return ['approve', ...rule, ...(sessionGrantEligible ? (['session'] as const) : []), ...(mayAllowEveryChat ? (['always'] as const) : []), 'deny'];
  }, [permission.runId, ruleEligible, sessionGrantEligible, approvalMode, mayAllowEveryChat]);
  const options: OptionItem[] = answers.map((answer, index) => ({
    key: String(index + 1),
    label: answer === 'approve'
      ? (permission.runId ? t('native.allowOnce') : t('permissionBanner.yes'))
      : answer === 'rule' ? t('native.allowPrefixOption', { prefix: proposedRule })
      : answer === 'session' ? (permission.runId ? sessionGrantLabel : getSessionLabel(t, permission.toolName))
      : answer === 'always' ? (approvalMode === 'always' ? t('native.allowFromNowOn') : everyChatLabel)
      : t(permission.runId ? 'native.deny' : 'permissionBanner.no'),
  }));

  const approveOptions = useCallback((): PermissionAnswerOptions => (
    networkEditable && network ? { network: true } : {}
  ), [networkEditable, network]);

  const handleOptionSelect = useCallback((index: number) => {
    const answer = answers[index];
    if (answer === 'approve') void onApprove(approveOptions());
    else if (answer === 'session') void onApproveForSession(approveOptions());
    else if (answer === 'always') void onApproveEveryChat?.(approveOptions());
    else if (answer === 'rule') {
      setRuleError('');
      setRulePrefix(proposedRule);
      setRuleScope('chat');
      setRuleOpen(true);
    } else onDeny();
  }, [answers, onApprove, onApproveForSession, onApproveEveryChat, onDeny, approveOptions, proposedRule]);

  const submitRule = useCallback(async () => {
    if (!isPlainRulePrefix(rulePrefix)) {
      setRuleError(t('native.ruleInvalid'));
      return;
    }
    setRuleError('');
    const accepted = await onApproveWithRule?.(rulePrefix.trim(), ruleScope);
    if (accepted !== false) setRuleOpen(false);
  }, [onApproveWithRule, rulePrefix, ruleScope, t]);

  /**
   * Cancelling is "stop what you are doing", not "no to this one file".
   *
   * A denial on its own only answers this request: the turn keeps running, and
   * Claude moves on to the next tool call and writes up the refusal — so an
   * interruption comes back as an answer. Ending the turn as well is what the
   * other two prompt panels already do (AcceptPlanPanel, AskUserQuestion).
   */
  const handleCancel = useCallback(() => {
    onDeny();
    stop();
  }, [onDeny, stop]);

  /*
   * No diff is drawn in this panel.
   *
   * It used to be: the change was shown inline, capped at a fixed height and
   * dropped to a single column below 720px, because the chat column is not wide
   * enough for two. Every one of those was a compromise forced by the container
   * rather than a choice about reviewing.
   *
   * The review is the sheet over the window (or a window of its own), and the
   * file name above is the way in.
   */

  return (
    <ApprovalPanel
      command={isCommand}
      busy={permission.status === 'sending'}
      error={ruleOpen ? undefined : (permission.error || (permission.status === 'held' ? t('diffPage.baseChanged.outside') : undefined))}
      title={nativeTitle ?? title}
      icon={iconFor(permission.toolName)}
      collapsedTitle={nativeTitle ?? t(parts.key, { ...parts.values, file: parts.file })}
      subtitle={subtitle}
      subtitleIsPath={!described && !!where}
      subtitleTitle={where ? parts.fullPath : undefined}
      notice={notice}
      hint={modeHint || undefined}
      preview={permission.runId ? (
        <NativePermissionPreview
          preview={permission.nativePreview}
          workingDirectory={place?.project?.path ?? workingDirectory}
          homeDirectory={homeDirectory}
          networkAllowed={network}
          showSafetyWarning={false}
        />
      ) : placeRow ?? (preview && (
        <pre data-command-text dir="ltr" className="m-0 flex max-h-40 gap-3 overflow-auto whitespace-pre-wrap break-all rounded-lg px-3 py-2.5 font-mono">
          <span className="shrink-0 font-sans text-label font-semibold leading-[1.6]">{preview.label}</span>
          <span className="min-w-0"><VisibleText text={preview.text} /></span>
        </pre>
      ))}
      beforeOptions={contentHidden || permission.runId || hiddenCharTexts.some(hasHiddenChars) ? <>
        {contentHidden && <p data-contents-hidden className="text-caption text-text-secondary">{t('contentsHidden.approval')}</p>}
        {/* In the fixed area, so it cannot scroll away from the answers. */}
        <HiddenCharsWarning texts={hiddenCharTexts} />
        {permission.runId && <CommandApprovalExtras
          preview={permission.nativePreview}
          networkAllowed={network}
          onNetworkChange={(allowed) => { setNetwork(allowed); if (allowed) setRuleOpen(false); }}
        >
          {ruleOpen && <RuleEditor
            prefix={rulePrefix}
            scope={ruleScope}
            error={ruleError || permission.error || ''}
            busy={permission.status === 'sending'}
            onPrefix={setRulePrefix}
            onScope={setRuleScope}
            onSubmit={() => { void submitRule(); }}
            onCancel={() => setRuleOpen(false)}
          />}
        </CommandApprovalExtras>}
      </> : undefined}
      hideAnswers={ruleOpen}
      options={options}
      onOptionSelect={handleOptionSelect}
      textareaPlaceholder={t('permissionBanner.textareaPlaceholder', { agent })}
      onTextSubmit={(text) => onDeny(text)}
      onCancel={handleCancel}
    />
  );
}
