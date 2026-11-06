import type { IdentityColor, IdentityIcon, NativeAgentDetail, NativeAgentFields, NativeTeamRef, NativeTeamTemplate } from '@/shared';

/**
 * The limits the core checks on an agent file, repeated here only to count and to warn while the
 * user types: the core's refusal is still what decides.
 */
export const MAX_NAME = 64;
export const MAX_DESCRIPTION = 1024;
/** The whole file, in bytes. */
export const MAX_FILE_BYTES = 32 * 1024;
export const MAX_TOOLS = 128;

/** A character a file name of an agent may hold. */
const NAME_CHAR = /^[A-Za-z0-9_-]$/;
/** A tool name an allow-list may hold (an MCP tool is `mcp__<server>__<tool>`). */
export const TOOL_NAME = /^[A-Za-z0-9_-]{1,64}$/;

/** Every character of [name] a file name of an agent cannot hold, each once, in order. */
export function badNameChars(name: string): string[] {
  const bad: string[] = [];
  for (const char of name) if (!NAME_CHAR.test(char) && !bad.includes(char)) bad.push(char);
  return bad;
}

/** Whether the core would take [name] as an agent's name. */
export function isAgentName(name: string): boolean {
  return name.length > 0 && name.length <= MAX_NAME && badNameChars(name).length === 0;
}

export const utf8Bytes = (text: string): number => new TextEncoder().encode(text).length;

/** The loader keeps a file's CRLF line ends in the instructions; a save compares with LF. */
export const lf = (text: string): string => text.replace(/\r\n/g, '\n');

/**
 * A name no agent has yet (names are file names, so the case is ignored): [base], else [base]-2,
 * [base]-3, cut so it stays within the 64 letters a name may have. Names are ASCII file names, so
 * the bases are never translated.
 */
export function freeAgentName(taken: string[], base: string): string {
  const lower = new Set(taken.map(name => name.toLowerCase()));
  const fit = (stem: string, suffix: string) => `${stem.slice(0, MAX_NAME - suffix.length)}${suffix}`;
  const first = fit(base, '');
  if (!lower.has(first.toLowerCase())) return first;
  for (let n = 2; ; n += 1) {
    const candidate = fit(base, `-${n}`);
    if (!lower.has(candidate.toLowerCase())) return candidate;
  }
}

/** The base of a new agent's name. */
export const NEW_AGENT_NAME = 'new-agent';
/** The name a copy of [name] is offered first. */
export const copyBase = (name: string): string => `${name.slice(0, MAX_NAME - '-copy'.length)}-copy`;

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
  color: IdentityColor | null;
  icon: IdentityIcon | null;
}

export function formOf(detail: NativeAgentDetail): AgentForm {
  return {
    name: detail.name,
    description: detail.description,
    instructions: lf(detail.instructions),
    tools: detail.tools ? [...detail.tools] : null,
    readOnly: detail.readOnly,
    color: detail.color ?? null,
    icon: detail.icon ?? null,
  };
}

export function emptyForm(name: string): AgentForm {
  return { name, description: '', instructions: '', tools: null, readOnly: false, color: null, icon: null };
}

/** What a create or an update sends for the form's fields. */
export function fieldsOf(form: AgentForm): NativeAgentFields {
  return {
    description: form.description,
    instructions: form.instructions,
    tools: form.tools,
    readOnly: form.readOnly,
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
