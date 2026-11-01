import { abbreviateHomeDir, isSameWorkingDir, relativeWorkingDir } from '@/shared';

/**
 * A path as a person reads it: Windows' `\\?\` long-path prefix is removed
 * where a normal spelling exists. The value itself is unchanged everywhere it
 * matters (the approval, the tool call, the journal); this is display only.
 */
export function displayPath(path: string): string {
  if (path.startsWith('\\\\?\\UNC\\')) return `\\\\${path.slice('\\\\?\\UNC\\'.length)}`;
  if (path.startsWith('\\\\?\\')) return path.slice('\\\\?\\'.length);
  return path;
}

/** The deepest directories kept when a path outside the project has to be shortened. */
const HINT_SEGMENTS = 2;

/**
 * A working directory as a card states it: relative to the project when it is
 * inside it, empty at the project's own root (there is nothing to add to
 * "PowerShell · 2 min"), `~`-style when it is under the home directory, and
 * otherwise its last two directories behind an ellipsis. The whole path is for
 * a tooltip or the technical details; this is the line a reader scans.
 */
export function displayWorkingDir(
  path: string,
  workingDirectory?: string | null,
  homeDirectory?: string | null,
): string {
  if (!path) return '';
  const normal = path.replace(/\\/g, '/');
  if (workingDirectory) {
    if (isSameWorkingDir(normal, workingDirectory)) return '';
    const inside = relativeWorkingDir(normal, workingDirectory);
    if (inside !== null) return inside;
  }
  if (homeDirectory) {
    const home = abbreviateHomeDir(path, homeDirectory);
    if (home.startsWith('~')) return home.replace(/\\/g, '/');
  }
  const parts = normal.split('/').filter(Boolean);
  return parts.length > HINT_SEGMENTS ? `…/${parts.slice(-HINT_SEGMENTS).join('/')}` : normal;
}

/** The unit a byte count is drawn in; the unit's word comes from the catalog. */
export type SizeUnit = 'bytes' | 'kilobytes' | 'megabytes';

/**
 * A byte count split into its number and its unit: KB above a kilobyte, MB
 * above a megabyte, plain bytes below. Approximate on purpose — the exact figure
 * belongs in the technical details, and the unit is translated by the caller.
 */
export function readableSize(bytes: number, locale?: string): { value: string; unit: SizeUnit } {
  const format = (value: number, maximumFractionDigits: number): string => {
    try {
      return new Intl.NumberFormat(locale, { maximumFractionDigits }).format(value);
    } catch {
      return String(Math.round(value));
    }
  };
  if (bytes >= 1024 * 1024) return { value: format(bytes / (1024 * 1024), 1), unit: 'megabytes' };
  if (bytes >= 1024) return { value: format(bytes / 1024, bytes < 10 * 1024 ? 1 : 0), unit: 'kilobytes' };
  return { value: format(bytes, 0), unit: 'bytes' };
}

/**
 * A millisecond duration in the shortest unit that keeps it exact: whole
 * minutes above a minute, otherwise seconds. The exact figure stays in the
 * details; this is the line a reader scans before approving.
 */
export function formatDuration(ms: number, words: { minute: (minutes: number) => string; second: (seconds: number) => string }): string {
  if (!Number.isFinite(ms) || ms <= 0) return '';
  const seconds = ms / 1000;
  if (seconds >= 60 && seconds % 60 === 0) return words.minute(seconds / 60);
  return words.second(Number.isInteger(seconds) ? seconds : Number(seconds.toFixed(1)));
}
