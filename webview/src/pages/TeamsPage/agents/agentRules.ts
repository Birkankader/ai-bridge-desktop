import type { IdentityColor, IdentityIcon, NativeAgentDetail, NativeAgentFields, NativeTeamRef, NativeTeamTemplate } from '@/shared';
import { MAX_NAME, badNameChars, freeFileName, lf } from '../fileNames';

export { MAX_NAME, badNameChars, copyBase, lf, utf8Bytes } from '../fileNames';

/**
 * The limits the core checks on an agent file, repeated here only to count and to warn while the
 * user types: the core's refusal is still what decides.
 */
export const MAX_DESCRIPTION = 1024;
/** The whole file, in bytes. */
export const MAX_FILE_BYTES = 32 * 1024;
export const MAX_TOOLS = 128;

/** A tool name an allow-list may hold (an MCP tool is `mcp__<server>__<tool>`). */
export const TOOL_NAME = /^[A-Za-z0-9_-]{1,64}$/;

/** Whether the core would take [name] as an agent's name. */
export function isAgentName(name: string): boolean {
  return name.length > 0 && name.length <= MAX_NAME && badNameChars(name).length === 0;
}

/** A name no agent has yet: see {@link freeFileName}. */
export const freeAgentName = freeFileName;

/** The base of a new agent's name. */
export const NEW_AGENT_NAME = 'new-agent';

/** The team templates that name [agent], in their list of agents or on a step. */
export function teamsNaming(templates: NativeTeamTemplate[], agent: string): NativeTeamRef[] {
  return templates
    .filter(template => template.agents.includes(agent) || (template.plan?.steps ?? []).some(step => step.agent === agent))
    .map(template => ({ id: template.id, name: template.name }));
}

/** The editor's form: the agent's fields, and its name (the file name). */
export interface AgentForm {
  name: string;
  description: string;
  instructions: string;
  tools: string[] | null;
  readOnly: boolean;
  /** The model ID as typed; empty is the chat's own model. */
  model: string;
  color: IdentityColor | null;
  icon: IdentityIcon | null;
}

/** A model ID is at most this many bytes, as the core checks. */
export const MAX_MODEL = 256;

export function formOf(detail: NativeAgentDetail): AgentForm {
  return {
    name: detail.name,
    description: detail.description,
    instructions: lf(detail.instructions),
    tools: detail.tools ? [...detail.tools] : null,
    readOnly: detail.readOnly,
    model: detail.model ?? '',
    color: detail.color ?? null,
    icon: detail.icon ?? null,
  };
}

export function emptyForm(name: string): AgentForm {
  return { name, description: '', instructions: '', tools: null, readOnly: false, model: '', color: null, icon: null };
}

/** What a create or an update sends for the form's fields. */
export function fieldsOf(form: AgentForm): NativeAgentFields {
  return {
    description: form.description,
    instructions: form.instructions,
    tools: form.tools,
    readOnly: form.readOnly,
    model: form.model.trim() || null,
    color: form.color,
    icon: form.icon,
  };
}

const sameTools = (a: string[] | null, b: string[] | null) =>
  a === null || b === null ? a === b : a.length === b.length && a.every((tool, index) => tool === b[index]);

export function sameForm(a: AgentForm, b: AgentForm): boolean {
  return a.name === b.name
    && a.description === b.description
    && lf(a.instructions) === lf(b.instructions)
    && sameTools(a.tools, b.tools)
    && a.readOnly === b.readOnly
    && a.model.trim() === b.model.trim()
    && a.color === b.color
    && a.icon === b.icon;
}

/**
 * What a copy of a saved agent is made from: its fields when it loads, else its exact text (a copy
 * of a file that does not load is refused by the core with the reason, as a create would be).
 */
export function copyContent(detail: NativeAgentDetail): NativeAgentFields | { raw: string } | null {
  if (!detail.problem) return fieldsOf(formOf(detail));
  return detail.text !== null ? { raw: detail.text } : null;
}
