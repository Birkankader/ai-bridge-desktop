/**
 * The looks an agent or a team can have: one of eight colours and one of a fixed set of icons.
 *
 * This file is the single source of both lists. The Rust core keeps the same lists in
 * `desktop/crates/ai-bridge-core/src/native/identity.rs`, and a Rust test reads this file and fails
 * when the two differ, so change both together.
 *
 * The colour names are Claude Code's own (`color` in an agent file), so a file works in both. `icon`
 * is AI Bridge's; Claude Code ignores a key it does not know. A value the app does not know is never
 * an error in a file: it is ignored and the default is drawn. Looks grant nothing.
 */

/** Claude Code's agent colours, in the order a picker shows them. */
export const IDENTITY_COLORS = ['red', 'orange', 'yellow', 'green', 'cyan', 'blue', 'purple', 'pink'] as const;

export type IdentityColor = (typeof IDENTITY_COLORS)[number];

/** The icon ids, each drawn with a Heroicon the app already bundles, in the order a picker shows them. */
export const IDENTITY_ICONS = [
  'map',
  'globe',
  'database',
  'chart',
  'beaker',
  'bug',
  'shield',
  'code',
  'terminal',
  'document',
  'book',
  'cube',
  'server',
  'cloud',
  'eye',
  'pencil',
  'puzzle',
  'rocket',
  'light-bulb',
  'academic-cap',
  'camera',
  'wrench',
  'sparkles',
  'users',
] as const;

export type IdentityIcon = (typeof IDENTITY_ICONS)[number];

export function isIdentityColor(value: unknown): value is IdentityColor {
  return typeof value === 'string' && (IDENTITY_COLORS as readonly string[]).includes(value);
}

export function isIdentityIcon(value: unknown): value is IdentityIcon {
  return typeof value === 'string' && (IDENTITY_ICONS as readonly string[]).includes(value);
}
