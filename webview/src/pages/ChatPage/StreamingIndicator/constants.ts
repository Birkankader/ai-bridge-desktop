// Icon frames (ping-pong)
export const BASE_FRAMES = ["·", "✢", "*", "✶", "✻", "✽"] as const;
export const ICON_FRAMES = [...BASE_FRAMES, ...[...BASE_FRAMES].reverse()];
/** Shown when the glyph does not animate; the first frame alone is a barely visible dot. */
export const STATIC_GLYPH = '✻';

/** Elapsed time stays hidden for quick replies, so it does not flicker in and out. */
export const ELAPSED_VISIBLE_AFTER_MS = 2000;
/** The CLI's own API retries are announced only once they outlast a passing blip. */
export const API_RETRY_VISIBLE_AFTER_MS = 5000;
