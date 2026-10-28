/**
 * The command line that does what a workspace does (board 2C, "Komut satırı
 * karşılığı"): start the CLI in the main project and pass every linked project as
 * `--add-dir`, with `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1` when the
 * linked projects' CLAUDE.md files should be read too.
 *
 * The CLI is the reference interface (CLAUDE.md, core principle 1): this line is
 * what a terminal user types to get the same session, so it has to be correct
 * for the shell it is pasted into. Paths are quoted for that shell as literals:
 * single quotes in both, so `$`, backticks, `[` and `]` mean nothing in them.
 */

export const CLAUDE_MD_ENV = 'CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD';

export type CliShell = 'powershell' | 'sh';

export interface CliCommandInput {
  mainProject: string;
  linkedProjects: readonly string[];
  readLinkedClaudeMd: boolean;
}

/**
 * Which shell the line is written for, judged from the main project's path: a
 * drive letter or a UNC share means Windows PowerShell, anything else a POSIX
 * shell. The path says where the terminal is; the machine the webview runs on
 * may not be the machine the project is on.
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

/**
 * The command line for [input] in [shell] (default: the one the main project's path implies).
 *
 * In PowerShell the variable is set for the terminal session, not for the one `claude` run the way
 * `NAME=1 claude` does in sh, so the line removes it again afterwards.
 */
export function buildCliCommand(input: CliCommandInput, shell: CliShell = shellForPath(input.mainProject)): string {
  const { mainProject, linkedProjects, readLinkedClaudeMd } = input;
  const claude = ['claude', ...linkedProjects.map((dir) => addDirArg(dir, shell))].join(' ');

  if (shell === 'powershell') {
    // -LiteralPath: `cd 'dir[1]'` would read the brackets as a wildcard.
    const steps = [`Set-Location -LiteralPath ${quotePowerShell(mainProject)}`];
    if (readLinkedClaudeMd) steps.push(`$env:${CLAUDE_MD_ENV}=1`);
    steps.push(claude);
    if (readLinkedClaudeMd) steps.push(`Remove-Item Env:${CLAUDE_MD_ENV}`);
    return steps.join('; ');
  }
  return `cd ${quoteSh(mainProject)} && ${readLinkedClaudeMd ? `${CLAUDE_MD_ENV}=1 ` : ''}${claude}`;
}
