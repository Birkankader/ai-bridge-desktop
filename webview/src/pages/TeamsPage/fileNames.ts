/**
 * Names that are file or folder names: an agent's file and a skill's folder take the same plain
 * set, and a copy or a new one takes the first name that is free. Repeated here only to warn and to
 * offer a free name while the user types: the core's refusal is still what decides.
 */
export const MAX_NAME = 64;

/** A character a name of an agent or a skill may hold. */
const NAME_CHAR = /^[A-Za-z0-9_-]$/;

/** Every character of [name] such a name cannot hold, each once, in order. */
export function badNameChars(name: string): string[] {
  const bad: string[] = [];
  for (const char of name) if (!NAME_CHAR.test(char) && !bad.includes(char)) bad.push(char);
  return bad;
}

export const utf8Bytes = (text: string): number => new TextEncoder().encode(text).length;

/** The loaders keep a file's CRLF line ends in the instructions; a save compares with LF. */
export const lf = (text: string): string => text.replace(/\r\n/g, '\n');

/**
 * A name nothing has yet (names are file names, so the case is ignored): [base], else [base]-2,
 * [base]-3, cut so it stays within the 64 letters a name may have. Names are ASCII file names, so
 * the bases are never translated.
 */
export function freeFileName(taken: string[], base: string): string {
  const lower = new Set(taken.map(name => name.toLowerCase()));
  const fit = (stem: string, suffix: string) => `${stem.slice(0, MAX_NAME - suffix.length)}${suffix}`;
  const first = fit(base, '');
  if (!lower.has(first.toLowerCase())) return first;
  for (let n = 2; ; n += 1) {
    const candidate = fit(base, `-${n}`);
    if (!lower.has(candidate.toLowerCase())) return candidate;
  }
}

/** The name a copy of [name] is offered first. */
export const copyBase = (name: string): string => `${name.slice(0, MAX_NAME - '-copy'.length)}-copy`;

/** A size in KiB with at most one decimal. */
export const kib = (bytes: number): string => (Math.round((bytes / 1024) * 10) / 10).toString();
