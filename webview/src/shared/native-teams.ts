import type { IdentityColor, IdentityIcon } from './identity';
import type { NativeTaskPlan } from './native-delegation';

/**
 * One saved team template of the built-in agent (`~/.ai-bridge/native-team-templates.json`): agents,
 * how many of their tasks work at once and an optional plan skeleton. It grants nothing.
 */
export interface NativeTeamTemplate {
  id: string;
  name: string;
  description: string;
  agents: string[];
  /** Absent means Child agents at once. */
  maxParallel?: number;
  /** In the shape of `propose_task_plan`, with no step locked. */
  plan?: NativeTaskPlan;
  /**
   * One of `IDENTITY_COLORS` / `IDENTITY_ICONS`, or absent. A save names only those (send `null` for
   * none); a value the app does not know in the file is dropped when it is read.
   */
  color?: IdentityColor;
  icon?: IdentityIcon;
  createdAt: string | null;
  updatedAt: string | null;
}

export interface NativeTeamTemplateList {
  templates: NativeTeamTemplate[];
  /** Set when the file could not be read: no templates are offered, and the file is kept as it is. */
  notice?: string;
}

/** The answer to a create or an update: the saved template and the whole list after it. */
export interface NativeTeamTemplateSaved {
  template: NativeTeamTemplate;
  templates: NativeTeamTemplate[];
}

/** What a message that carried a team keeps in its `turn_started` record: the template as it was then. */
export interface NativeTeamRecord {
  type: 'team';
  id: string;
  name: string;
  agents: string[];
  /** The template's agents that were turned off or removed when the message was sent. */
  unavailable: string[];
  maxParallel?: number;
  plan?: NativeTaskPlan;
  /** The look the template had then, so the chip on a sent message keeps it. */
  color?: IdentityColor;
  icon?: IdentityIcon;
}

/**
 * A team template save that failed because of one step of its plan skeleton answers with an error
 * that starts with `[step <id>] ` (the core's `teams::step_error`); any other error has no prefix.
 */
export const TEAM_STEP_ERROR_PREFIX = /^\[step ([A-Za-z0-9_-]+)\] /;

/** Splits a save error into the step id it concerns (null when none) and the sentence to show. */
export function parseTeamStepError(error: string): { stepId: string | null; message: string } {
  const match = TEAM_STEP_ERROR_PREFIX.exec(error);
  return match ? { stepId: match[1], message: error.slice(match[0].length) } : { stepId: null, message: error };
}
