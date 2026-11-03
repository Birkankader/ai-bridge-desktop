import { usePendingToolRequests } from './usePendingToolRequests';

export type PermissionRiskLevel = 'low' | 'medium' | 'high';

export interface PendingPermission {
  runId?: string;
  nativePreview?: unknown;
  sessionId?: string;
  status?: 'sending' | 'held';
  error?: string;
  controlRequestId: string;
  toolName: string;
  toolUseId: string;
  input: Record<string, unknown>;
  riskLevel: PermissionRiskLevel;
  description: string;
}

function assessRiskLevel(toolName: string, input: Record<string, unknown>): PermissionRiskLevel {
  if (toolName === 'mcp_sampling') return 'high';
  if (toolName === 'Bash' || toolName === 'PowerShell' || toolName === 'run_command' || toolName === 'start_process') return 'high';
  if (toolName === 'Write' || toolName === 'Edit' || toolName === 'edit_file' || toolName === 'write_file') {
    const path = (input.file_path as string) || (input.path as string) || '';
    if (path.includes('/etc/') || path.includes('/System/') || path.includes('C:\\Windows\\')) {
      return 'high';
    }
    return 'medium';
  }
  if (toolName === 'apply_patch') return 'medium';
  if (toolName === 'Delete') return 'high';
  return 'low';
}

function generateDescription(toolName: string, input: Record<string, unknown>): string {
  switch (toolName) {
    case 'mcp_sampling':
      return 'MCP server sampling request';
    case 'Bash':
    case 'PowerShell':
      return `Execute: ${(input.command as string) || 'Unknown command'}`;
    case 'Write':
      return `Write file: ${(input.file_path as string) || 'Unknown'}`;
    case 'Edit':
      return `Edit file: ${(input.file_path as string) || 'Unknown'}`;
    case 'Delete':
      return `Delete file: ${(input.file_path as string) || 'Unknown'}`;
    case 'Read':
      return `Read file: ${(input.file_path as string) || 'Unknown'}`;
    case 'Glob':
      return `Search files: ${(input.pattern as string) || 'Unknown'}`;
    case 'Grep':
      return `Search content: ${(input.pattern as string) || 'Unknown'}`;
    case 'WebFetch':
      return `Fetch URL: ${(input.url as string) || 'Unknown'}`;
    case 'WebSearch':
      return `Web search: ${(input.query as string) || 'Unknown'}`;
    case 'NotebookEdit':
      return `Edit notebook: ${(input.notebook_path as string) || 'Unknown'}`;
    default:
      return `Use tool: ${toolName}`;
  }
}

// `ask_user` waits on the same plumbing but is a question, drawn by usePendingNativeQuestion.
const acceptsPermission = (name: string) => name !== 'AskUserQuestion' && name !== 'ExitPlanMode' && name !== 'ask_user';

export function usePendingPermissions() {
  const state = usePendingToolRequests(acceptsPermission);
  return { ...state, pending: state.pending ? {
    ...state.pending,
    riskLevel: assessRiskLevel(state.pending.toolName, state.pending.input),
    description: generateDescription(state.pending.toolName, state.pending.input),
  } : null };
}
