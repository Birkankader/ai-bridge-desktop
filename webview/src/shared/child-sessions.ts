/**
 * What the core says about the chats a conversation started, whichever runtime it is on
 * (`GET_CHILD_SESSIONS`). `kind` says how a row opens: a built-in child is a real chat of its own,
 * Claude Code keeps a subagent's transcript next to the session, and an ACP harness only leaves the
 * call in its parent's history.
 */
export interface ChildSessionRow {
  id: string;
  kind: 'native' | 'claude' | 'acp';
  parentSessionId: string;
  title: string;
  status: string;
  createdAt?: string;
  updatedAt?: string;
  /** Built-in child. */
  taskId?: string;
  rootRunId?: string;
  childRunId?: string;
  readOnly?: boolean;
  /** The user's agent that runs a built-in child; null or absent for the general agent. */
  agent?: string | null;
  /** Claude Code subagent. */
  agentId?: string;
  agentType?: string;
  transcriptDir?: string;
  /** ACP harness subagent. */
  prompt?: string;
  result?: string;
}

/** The root chat and task of a built-in child session (`GET_SESSION_PARENT`). */
export interface SessionParent {
  rootSessionId: string;
  rootRunId: string;
  taskId: string;
  childSessionId: string;
  childRunId: string;
  title: string;
  status: string;
  readOnly?: boolean;
}
