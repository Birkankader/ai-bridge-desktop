import type { CommandRun, TerminalState, TerminalTab } from '../panels/terminalStore';
import { terminalsOf } from '../panels/terminalStore';

export type CommandKind = 'test' | 'build' | 'start' | 'lint';
const KINDS: readonly CommandKind[] = ['test', 'build', 'start', 'lint'];

/** A command of the user's own, as the core keeps it in projects.json. */
export interface ProjectCommand {
  id: string;
  name: string;
  command: string;
}

/** A command the project's build files suggest. */
export interface FoundCommand {
  kind: CommandKind;
  command: string;
}

export interface ProjectCommandsAnswer {
  status?: string;
  error?: string;
  commands?: ProjectCommand[];
  found?: FoundCommand[];
}

/** What the project suggests, without what the user keeps already and what this version cannot name. */
export function suggested(answer: ProjectCommandsAnswer): FoundCommand[] {
  const own = new Set((answer.commands ?? []).map(({ command }) => command));
  return (answer.found ?? []).filter(({ kind, command }) => KINDS.includes(kind) && !own.has(command));
}

/** How long the button says that a command finished well. */
export const PASSED_SHOWN_MS = 10_000;

export interface ShownRun {
  run: CommandRun;
  outcome: 'running' | 'passed' | 'failed';
}

/**
 * What the button says: the newest command that runs, else how the last one ended. A failure stays
 * until the user has looked (`noticed`), a good end goes by itself.
 */
export function shownRun(state: TerminalState, workingDir: string | null, now: number): ShownRun | null {
  const runs = terminalsOf(state, workingDir).filter((tab): tab is TerminalTab & { run: CommandRun } => tab.run !== undefined);
  const running = runs.filter((tab) => tab.exitCode === undefined).pop();
  if (running) return { run: running.run, outcome: 'running' };
  const last = runs.filter((tab) => !tab.noticed).sort((a, b) => (a.endedAt ?? 0) - (b.endedAt ?? 0)).pop();
  if (!last) return null;
  if (last.exitCode !== 0) return { run: last.run, outcome: 'failed' };
  return now - (last.endedAt ?? 0) < PASSED_SHOWN_MS ? { run: last.run, outcome: 'passed' } : null;
}
