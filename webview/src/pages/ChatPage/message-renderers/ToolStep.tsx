import { useId, useMemo, type ReactNode } from 'react';
import { useTranslation } from '@/i18n';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { ProjectTag } from '@/components/Workspaces/ProjectTag';
import { placeOfToolUse } from '@/workspaces/toolPlace';
import type { ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import type { LoadedMessageDto } from '@/types';
import { cn } from '@/utils/cn';
import { InsideStepContext, StepGroupContext, useInStepGroup, type ToolStatus } from './ToolRenderers/common';
import { useAwaitingApprovalToolId } from './ToolRenderers/common/awaitingApproval';
import { toolResultText } from './ToolRenderers/common/toolStatus';
import { describeToolStep } from './stepSummary';
import { OutputPeek } from './components/OutputPeek';
import { ledgerVerbKey, StepLine, STEP_TARGET_MARKER, type StepTone } from './StepLine';
import { useLedgerView } from '@/hooks/useLedgerView';
import { useRememberedOpen } from '../rememberedOpen';

/** The tools whose answer is a command's output, which a closed step shows the end of. */
const COMMAND_TOOLS = new Set(['Bash', 'PowerShell']);

interface Props {
  toolUse: ToolUseBlockDto;
  toolResult?: LoadedMessageDto;
  status: ToolStatus;
  /** The renderer's full detail, drawn when the step is open. */
  children: ReactNode;
}

function toneOf(status: ToolStatus): StepTone {
  if (status === 'error' || status === 'declined') return 'error';
  if (status === 'progress') return 'progress';
  return 'normal';
}

/**
 * One tool call as a compact line (icon, verb, target, short result) that opens
 * to the renderer's full detail.
 *
 * Failed and declined calls open by default: what went wrong is the thing the
 * reader wants to see. Everything else starts closed, a command with the last
 * lines it printed under it; opening it shows exactly what the renderer always
 * showed. The detail is not mounted while closed, so
 * a long transcript does not pay for diffs and outputs nobody has opened.
 */
export function ToolStep({ toolUse, toolResult, status, children }: Props) {
  const { t, i18n } = useTranslation('chatTools');
  const bodyId = useId();
  const grouped = useInStepGroup();
  // A step of the Ledger view is a line of the record, never a card.
  const ledger = useLedgerView();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const chatWorkspace = useChatWorkspace();
  const awaitingApproval = useAwaitingApprovalToolId() === toolUse.id;
  const [toggled, setToggled] = useRememberedOpen(toolUse.id);
  const expanded = toggled ?? (status === 'error' || status === 'declined');

  // In a workspace the step names the project it acts in (a tag), and paths are
  // written relative to that project rather than to the main one.
  const place = useMemo(
    () => chatWorkspace && chatWorkspace.projects.length > 1
      ? placeOfToolUse(toolUse.name, toolUse.input as Record<string, unknown> | undefined, chatWorkspace.projects)
      : null,
    [chatWorkspace, toolUse.name, toolUse.input],
  );

  const summary = useMemo(
    () => describeToolStep({
      toolUse, toolResult, status, locale: i18n.language, awaitingApproval,
      workingDirectory: place?.project?.path ?? workingDirectory,
      ...(place?.hadCd ? { shortCommand: place.shortCommand } : {}),
    }),
    [toolUse, toolResult, status, workingDirectory, i18n.language, place, awaitingApproval],
  );
  // The file the row is about, for the context menu: the describer's own answer
  // (built-in file tools), else the first path-shaped argument (an MCP tool).
  const input = (toolUse.input && typeof toolUse.input === 'object' ? toolUse.input : {}) as Record<string, unknown>;
  const filePath = summary.targetTitle
    ?? [input.file_path, input.path, input.notebook_path].find((value): value is string => typeof value === 'string' && value !== '');

  return (
    <div
      data-tool-step
      data-status={status}
      {...(filePath ? { 'data-file-path': filePath } : {})}
      className={cn(grouped || ledger ? '' : 'my-1.5 rounded-[10px] border border-border-default bg-surface-raised')}
    >
      <StepLine
        verb={ledgerVerbKey(summary.sentence, toolUse.name)}
        icon={summary.icon}
        sentence={t(`step.sentence.${summary.sentence}`, { target: STEP_TARGET_MARKER })}
        target={summary.target}
        detail={summary.detail}
        stat={summary.stat}
        result={summary.result}
        tone={awaitingApproval ? 'normal' : toneOf(status)}
        expanded={expanded}
        bodyId={bodyId}
        onToggle={() => setToggled(!expanded)}
        projectTag={place?.project && (
          <ProjectTag name={place.project.name} colorIndex={place.project.colorIndex} title={place.project.path} />
        )}
      />
      {!expanded && !ledger && status === 'success' && toolResult && COMMAND_TOOLS.has(toolUse.name) && (
        <OutputPeek text={toolResultText(toolResult)} onOpen={() => setToggled(true)} />
      )}
      {expanded && (
        <div id={bodyId} data-step-detail className="border-t border-border-subtle px-3 pb-2 pt-2 ps-[2.25rem]">
          <StepGroupContext.Provider value={false}>
            <InsideStepContext.Provider value>{children}</InsideStepContext.Provider>
          </StepGroupContext.Provider>
        </div>
      )}
    </div>
  );
}
