import { useCallback, useMemo } from 'react';
import type { TFunction } from 'i18next';
import { CommandLineIcon, DocumentTextIcon, PencilSquareIcon, PuzzlePieceIcon, WrenchIcon } from '@heroicons/react/24/outline';
import { ApprovalPanel } from './ApprovalPanel';
import { OptionItem } from './ApprovalPanel/OptionButton';
import { TitleWithFileLink } from './PermissionBanner/TitleWithFileLink';
import { NativePermissionPreview } from './PermissionBanner/NativePermissionPreview';
import { useChatStreamContext } from '../../contexts/ChatStreamContext';
import { useOpenDiffReview } from '../../hooks/useOpenDiffReview';
import { useAutoOpenDiffReview } from '../../hooks/useAutoOpenDiffReview';
import { PendingPermission } from '../../hooks/usePendingPermissions';
import { parseWorkflowName } from '@/utils/workflowName';
import { humanizeMcpToolName, mcpToolSessionScopeLabel } from './message-renderers/ToolRenderers/Mcp/humanize';
import { useTranslation } from '@/i18n';
import { FILE_EDIT_TOOLS } from '@/shared';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { ProjectTag } from '@/components/Workspaces/ProjectTag';
import { placeOfToolUse, type ToolPlace } from '@/workspaces/toolPlace';
import { basenameOf, directoryHint } from './message-renderers/stepSummary';

interface Props {
  permission: PendingPermission;
  onApprove: () => void;
  onApproveForSession: () => void;
  onDeny: (reason?: string) => Promise<boolean> | void;
}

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
function titleParts(toolName: string, input: Record<string, unknown>): TitleParts {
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
  const withFile = (yes: string, no: string): TitleParts =>
    file ? { key: yes, values: { file }, file, fullPath } : { key: no, values: {}, file: '', fullPath: '' };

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
    case 'Bash':
      return { key: 'permissionBanner.runCommand', values: {}, file: '', fullPath: '' };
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
  if (toolName === 'Bash' || toolName === 'PowerShell') return <CommandLineIcon />;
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
      ? <code dir="ltr" className="max-w-[16rem] truncate font-mono text-[0.923rem]" title={place.dir}>{place.dir}</code>
      : null;

  if (!isShell) {
    if (!place.project) return null;
    return (
      <div data-permission-place className="flex items-center gap-2 text-[0.9615rem] text-text-secondary">
        <span>{t('permission.fileIn')}</span>
        {where}
      </div>
    );
  }

  return (
    <div data-permission-place className="overflow-hidden rounded-lg border border-border-subtle bg-surface-hover">
      <div className="flex items-start gap-3 px-3 py-2.5">
        <span className="shrink-0 pt-px font-sans text-[0.923rem] font-semibold leading-[1.6] text-text-secondary">{toolName}</span>
        <pre dir="ltr" className="m-0 max-h-40 min-w-0 flex-1 overflow-auto whitespace-pre-wrap break-all font-mono text-[1.0385rem] text-text-primary">
          {place.hadCd ? place.shortCommand : command}
        </pre>
        {where && (
          <span className="flex shrink-0 items-center gap-2 text-[0.9615rem] text-text-secondary">
            <span>{t('permission.runsIn')}</span>
            {where}
          </span>
        )}
      </div>
      {place.hadCd && (
        <pre dir="ltr" className="m-0 max-h-32 overflow-auto whitespace-pre-wrap break-all border-t border-border-subtle px-3 py-2 font-mono text-[0.923rem] text-text-secondary">
          {t('permission.fullCommand')}: {command}
        </pre>
      )}
    </div>
  );
}

export function PermissionBanner(props: Props) {
  const { permission, onApprove, onApproveForSession, onDeny } = props;
  const { stop } = useChatStreamContext();
  const openDiffReview = useOpenDiffReview();
  const { t } = useTranslation('chat');
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const nativeProposal = permission.nativePreview && typeof permission.nativePreview === 'object' ? permission.nativePreview as Record<string, unknown> : null;
  const nativeMcp = !!permission.runId && nativeProposal?.tool === 'mcp';
  const nativeSampling = !!permission.runId && nativeProposal?.tool === 'mcp_sampling';
  const nativeMcpTitle = nativeMcp ? t('native.mcpAllow', { server: String(nativeProposal.serverName), tool: String(nativeProposal.originalToolName) }) : undefined;
  const nativeSamplingTitle = nativeSampling ? t('native.samplingAllow', {
    server: String(nativeProposal.serverName),
    model: String((nativeProposal.provider as Record<string, unknown> | undefined)?.model ?? ''),
  }) : undefined;
  const nativeTitle = nativeSamplingTitle ?? nativeMcpTitle;
  const chatWorkspace = useChatWorkspace();
  // In a workspace the card says which project the request acts in.
  const place = useMemo(
    () => chatWorkspace && chatWorkspace.projects.length > 1
      ? placeOfToolUse(permission.toolName, permission.input, chatWorkspace.projects)
      : null,
    [chatWorkspace, permission.toolName, permission.input],
  );

  const parts = useMemo(
    () => titleParts(permission.toolName, permission.input),
    [permission.toolName, permission.input],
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
  // A workflow's description, or the line a shell command was given to say why it runs.
  const described = (isWorkflow || isShell) && typeof permission.input.description === 'string' ? permission.input.description : undefined;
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
    permission.toolName === 'edit_file' || permission.toolName === 'write_file'
    || permission.toolName === 'run_command' || permission.toolName === 'read_mcp_resource'
    || (permission.toolName.startsWith('mcp_') && permission.toolName !== 'mcp_sampling'));
  const sessionGrantLabel = permission.toolName === 'edit_file' || permission.toolName === 'write_file'
    ? t('native.allowSessionEdits')
    : permission.toolName === 'run_command' ? t('native.allowSessionCommand')
    : permission.toolName === 'read_mcp_resource' ? t('native.allowSessionResource')
    : t('native.allowSessionMcp');
  const options: OptionItem[] = useMemo(() => permission.runId ? [
    { key: '1', label: t('native.allowOnce') },
    ...(sessionGrantEligible ? [{ key: '2', label: sessionGrantLabel }] : []),
    { key: sessionGrantEligible ? '3' : '2', label: t('native.deny') },
  ] : [
    { key: '1', label: t('permissionBanner.yes') },
    { key: '2', label: getSessionLabel(t, permission.toolName) },
    { key: '3', label: t('permissionBanner.no') },
  ], [t, permission.toolName, permission.runId, sessionGrantEligible, sessionGrantLabel]);

  const handleOptionSelect = useCallback((index: number) => {
    if (index === 0) onApprove();
    else if (permission.runId) {
      if (index === 1 && sessionGrantEligible) onApproveForSession();
      else onDeny();
    } else if (index === 1) onApproveForSession();
    else if (index === 2) onDeny();
  }, [onApprove, onApproveForSession, onDeny, permission.runId, sessionGrantEligible]);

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
      busy={permission.status === 'sending'}
      error={permission.error || (permission.status === 'held' ? t('diffPage.baseChanged.outside') : undefined)}
      title={nativeTitle ?? title}
      icon={iconFor(permission.toolName)}
      collapsedTitle={nativeTitle ?? t(parts.key, { ...parts.values, file: parts.file })}
      subtitle={subtitle}
      subtitleIsPath={!described && !!where}
      subtitleTitle={where ? parts.fullPath : undefined}
      notice={notice}
      preview={permission.runId ? <NativePermissionPreview preview={permission.nativePreview} /> : placeRow ?? (preview && (
        <pre dir="ltr" className="m-0 flex max-h-40 gap-3 overflow-auto whitespace-pre-wrap break-all rounded-lg border border-border-subtle bg-surface-hover px-3 py-2.5 font-mono text-[1.0385rem] text-text-primary">
          <span className="shrink-0 font-sans text-[0.923rem] font-semibold leading-[1.6] text-text-secondary">{preview.label}</span>
          {preview.text}
        </pre>
      ))}
      options={options}
      onOptionSelect={handleOptionSelect}
      textareaPlaceholder={t('permissionBanner.textareaPlaceholder')}
      onTextSubmit={(text) => onDeny(text)}
      onCancel={handleCancel}
    />
  );
}
