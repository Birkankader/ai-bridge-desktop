/**
 * The command-line form of linking a project: `--add-dir <path>`, which is what a
 * terminal user types to get what the `@` menu's "Link and add" does.
 *
 * The CLI is the reference interface (CLAUDE.md, core principle 1), so the line has
 * to be correct for the shell it is pasted into. Paths are quoted for that shell as
 * literals: single quotes in both, so `$`, backticks, `[` and `]` mean nothing in them.
 */

export type CliShell = 'powershell' | 'sh';

/**
 * Which shell a line is written for, judged from a project's path: a drive letter
 * or a UNC share means Windows PowerShell, anything else a POSIX shell. The path
 * says where the terminal is; the machine the webview runs on may not be the
 * machine the project is on.
 */
export function shellForPath(path: string): CliShell {
  return /^[A-Za-z]:[\\/]/.test(path) || path.startsWith('\\\\') ? 'powershell' : 'sh';
}

/**
 * [text] as a PowerShell single-quoted (literal) string: nothing in it is interpreted, so `$`, the
 * backtick and the `[` `]` of a wildcard stay as written. The only character that matters is a
 * single quote, which is doubled. PowerShell also reads the typographic single quotes (U+2018,
 * U+2019, U+201A, U+201B) as quotes and ends the string at one, so those are doubled too.
 */
export function quotePowerShell(text: string): string {
  return `'${text.replace(/['‘’‚‛]/g, (char) => char + char)}'`;
}

/** [text] as a POSIX single-quoted string: an embedded quote closes the string, is escaped, and reopens it. */
export function quoteSh(text: string): string {
  return `'${text.replace(/'/g, `'\\''`)}'`;
}

/** [path] quoted for [shell] (default: the one the path implies). */
export function quotePath(path: string, shell: CliShell = shellForPath(path)): string {
  return shell === 'powershell' ? quotePowerShell(path) : quoteSh(path);
}

/** `--add-dir <path>`, the path quoted for [shell] (default: the one the path implies). */
export function addDirArg(path: string, shell: CliShell = shellForPath(path)): string {
  return `--add-dir ${quotePath(path, shell)}`;
}
