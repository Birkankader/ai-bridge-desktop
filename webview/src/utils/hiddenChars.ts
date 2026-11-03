/**
 * Characters that change what a line looks like without showing up in it: bidirectional controls
 * (U+202A–202E, U+2066–2069), zero-width characters (U+200B–200D) and the byte order mark (U+FEFF).
 * In a command or a path they can make the text on an approval card read differently from what runs.
 *
 * Nothing here removes one: what runs still holds them. They are written out as `\uXXXX` so that
 * what the user reads and approves is what runs.
 */
const HIDDEN_PATTERN = '[\\u200B-\\u200D\\u202A-\\u202E\\u2066-\\u2069\\uFEFF]';

function codePoint(char: string): string {
  return char.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0');
}

export function hasHiddenChars(text: string): boolean {
  return new RegExp(HIDDEN_PATTERN).test(text);
}

/** [text] with each hidden character written as `\uXXXX`, for places that take a plain string. */
export function escapeHiddenChars(text: string): string {
  return text.replace(new RegExp(HIDDEN_PATTERN, 'g'), char => `\\u${codePoint(char)}`);
}

export interface HiddenCharPart {
  text: string;
  /** This part is one escaped hidden character, to be drawn so it cannot be taken for typed text. */
  hidden: boolean;
}

/** [text] cut around its hidden characters, each already written as `\uXXXX`. */
export function splitHiddenChars(text: string): HiddenCharPart[] {
  const parts: HiddenCharPart[] = [];
  let from = 0;
  for (const match of text.matchAll(new RegExp(HIDDEN_PATTERN, 'g'))) {
    if (match.index > from) parts.push({ text: text.slice(from, match.index), hidden: false });
    parts.push({ text: `\\u${codePoint(match[0])}`, hidden: true });
    from = match.index + match[0].length;
  }
  if (from < text.length) parts.push({ text: text.slice(from), hidden: false });
  return parts;
}

/** Which hidden characters [texts] hold, as `U+XXXX`, each once and in the order of the code points. */
export function hiddenCharNames(texts: readonly string[]): string[] {
  const found = new Set<string>();
  for (const text of texts) {
    for (const match of text.matchAll(new RegExp(HIDDEN_PATTERN, 'g'))) found.add(`U+${codePoint(match[0])}`);
  }
  return [...found].sort();
}

function strings(value: unknown): string[] {
  if (typeof value === 'string') return [value];
  return Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : [];
}

/** The fields of a request that name what will run or which file it touches. */
const REQUEST_FIELDS = [
  'command', 'file_path', 'notebook_path', 'path', 'paths', 'staged', 'url', 'query', 'uri', 'cwd', 'shell', 'environment',
  'endpointOrCommand', 'branch', 'previousBranch', 'message', 'rulePrefix', 'description',
] as const;

/**
 * Every text of an approval that says what runs or what it touches: the shell command, the file
 * paths, the arguments of an MCP call. The content of a file edit is not one of them: it is reviewed
 * as a diff, and a byte order mark or an emoji in a file is ordinary there.
 */
export function approvalTexts(input: Record<string, unknown>, nativePreview: unknown): string[] {
  const preview = nativePreview && typeof nativePreview === 'object' ? nativePreview as Record<string, unknown> : {};
  const texts = [input, preview].flatMap(source => REQUEST_FIELDS.flatMap(field => strings(source[field])));
  if (Array.isArray(preview.files)) {
    for (const file of preview.files as Array<{ path?: unknown } | null>) texts.push(...strings(file?.path));
  }
  if (preview.arguments !== undefined) texts.push(JSON.stringify(preview.arguments) ?? '');
  return texts;
}
