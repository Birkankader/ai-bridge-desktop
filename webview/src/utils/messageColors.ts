/** Same rule as the backend validator: a 6-digit hex color or nothing. */
export const MESSAGE_COLOR_PATTERN = /^#[0-9a-fA-F]{6}$/;

/** Swatches offered in Appearance; any other '#RRGGBB' can be typed. */
export const MESSAGE_COLOR_PRESETS = [
  '#3574F0', '#6A5CFF', '#14B8A6', '#22A06B', '#E8833A', '#D9468F', '#E5484D', '#8B8D98',
] as const;

export function isMessageColor(value: unknown): value is string {
  return typeof value === 'string' && MESSAGE_COLOR_PATTERN.test(value);
}

/**
 * '#3574F0' → '53 116 240', the channel form every `--*-rgb` token uses, so CSS
 * can apply its own alpha (`rgb(var(--user-message-rgb) / .12)`).
 */
export function messageColorChannels(hex: string): string {
  const value = parseInt(hex.slice(1), 16);
  return `${(value >> 16) & 255} ${(value >> 8) & 255} ${value & 255}`;
}
