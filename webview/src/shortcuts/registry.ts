import { useSyncExternalStore } from 'react';
import { isMac } from '@/config/environment';

/**
 * Every key the user can rebind, in one place: the handlers ask {@link shortcutMatches} and the
 * hints ask {@link shortcutLabel}, so a binding changed in Settings changes both.
 *
 * A key combination is written `Mod+Shift+N`: `Mod` is Ctrl, or Cmd on a Mac (either one answers, as
 * the app's keys always have), then `Alt` and `Shift`, then the key. A letter is upper case; another
 * key is its unshifted character on a US layout (`.`) or its `KeyboardEvent.key` name (`F2`).
 */
export type ShortcutId =
  | 'command-palette'
  | 'new-chat'
  | 'new-window'
  | 'search-chats'
  | 'toggle-rail'
  | 'open-settings'
  | 'find-in-chat'
  | 'toggle-terminal'
  | 'toggle-task-board'
  | 'focus-composer'
  | 'toggle-changes'
  | 'toggle-panels'
  | 'previous-chat'
  | 'next-chat'
  | 'next-waiting'
  | 'next-tab'
  | 'previous-tab'
  | 'close-tab'
  | 'send-terminal-selection'
  | 'mention-file'
  | 'command-panel'
  | 'switch-model'
  | 'rotate-model'
  | 'clear-conversation';

/** In the order Settings lists them. */
export const SHORTCUTS: ReadonlyArray<{ id: ShortcutId; combo: string }> = [
  { id: 'command-palette', combo: 'Mod+K' },
  { id: 'new-chat', combo: 'Mod+N' },
  { id: 'new-window', combo: 'Mod+Shift+N' },
  { id: 'search-chats', combo: 'Mod+Shift+K' },
  { id: 'toggle-rail', combo: 'Mod+B' },
  { id: 'open-settings', combo: 'Mod+,' },
  { id: 'find-in-chat', combo: 'Mod+F' },
  { id: 'toggle-terminal', combo: 'Mod+`' },
  { id: 'toggle-task-board', combo: 'Mod+Alt+B' },
  { id: 'focus-composer', combo: 'Mod+L' },
  { id: 'toggle-changes', combo: 'Mod+Shift+D' },
  { id: 'toggle-panels', combo: 'Mod+J' },
  { id: 'previous-chat', combo: 'Mod+PageUp' },
  { id: 'next-chat', combo: 'Mod+PageDown' },
  { id: 'next-waiting', combo: 'Mod+Shift+J' },
  { id: 'next-tab', combo: 'Mod+Tab' },
  { id: 'previous-tab', combo: 'Mod+Shift+Tab' },
  { id: 'close-tab', combo: 'Mod+W' },
  { id: 'send-terminal-selection', combo: 'Mod+Shift+L' },
  { id: 'mention-file', combo: 'Mod+P' },
  { id: 'command-panel', combo: 'Mod+Shift+P' },
  { id: 'switch-model', combo: 'Mod+Shift+M' },
  { id: 'rotate-model', combo: 'Mod+Shift+.' },
  { id: 'clear-conversation', combo: 'Mod+Shift+C' },
];

export type FixedShortcutId = 'cycle-mode' | 'interrupt-send' | 'find-next' | 'zoom' | 'review-accept' | 'review-reject' | 'review-next' | 'review-previous' | 'system-dictation';

/**
 * Keys with a fixed meaning. Settings lists them so the list is the whole truth, and they cannot be
 * taken: each belongs to a place of its own (the composer, the review sheet) and is checked there.
 * The send key and voice control's key are not among them: they are settings of other pages, which
 * the shortcuts page shows with a way there.
 */
export const FIXED_SHORTCUTS: ReadonlyArray<{ id: FixedShortcutId; combos: readonly string[] }> = [
  { id: 'cycle-mode', combos: ['Shift+Tab'] },
  { id: 'interrupt-send', combos: ['Alt+Enter'] },
  { id: 'find-next', combos: ['F3', 'Shift+F3'] },
  { id: 'zoom', combos: ['Mod+=', 'Mod+-', 'Mod+0'] },
  { id: 'review-accept', combos: ['Mod+Enter'] },
  { id: 'review-reject', combos: ['Mod+Backspace'] },
  { id: 'review-next', combos: ['Alt+ArrowDown'] },
  { id: 'review-previous', combos: ['Alt+ArrowUp'] },
  // The dictation window's key, registered with Windows for every program while the app runs.
  { id: 'system-dictation', combos: ['Mod+Alt+Space'] },
];

/**
 * The text field's own keys, the plus and underscore forms of zoom, and the file picker's Alt+S:
 * listing them would add nothing, taking them would break what they do.
 */
const EDITING_KEYS: ReadonlySet<string> = new Set([
  'Mod+A', 'Mod+C', 'Mod+V', 'Mod+X', 'Mod+Y', 'Mod+Z', 'Mod+Shift+Z', 'Mod+Shift+V', 'Mod+Shift+=', 'Mod+Shift+-', 'Alt+S',
]);

const DEFAULTS: ReadonlyMap<ShortcutId, string> = new Map(SHORTCUTS.map(({ id, combo }) => [id, combo]));

/** The character on the key, whatever Shift made of it on a US layout. */
const SHIFTED: Readonly<Record<string, string>> = {
  '~': '`', '!': '1', '@': '2', '#': '3', $: '4', '%': '5', '^': '6', '&': '7', '*': '8', '(': '9', ')': '0',
  _: '-', '+': '=', '{': '[', '}': ']', '|': '\\', ':': ';', '"': "'", '<': ',', '>': '.', '?': '/',
};

/** `KeyboardEvent.code` of the keys whose character moves between layouts. */
const CODE_KEYS: Readonly<Record<string, string>> = {
  Backquote: '`', Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Backslash: '\\',
  Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Slash: '/',
};

function codeKey(code: string): string | null {
  const letter = /^Key([A-Z])$/.exec(code);
  if (letter) return letter[1];
  const digit = /^Digit(\d)$/.exec(code);
  if (digit) return digit[1];
  return CODE_KEYS[code] ?? null;
}

const LATIN_LETTER = /^[a-zA-Z]$/;

/**
 * The names the pressed key answers to.
 *
 * A latin letter is that letter and nothing else, so Ctrl+B on the key Dvorak puts X on is not cut
 * with a different name. Any other character also answers to its physical key: a Russian layout's
 * Ctrl+т is Ctrl+N, and Ctrl+Shift+. arrives as `>`.
 */
function eventKeys(e: Pick<KeyboardEvent, 'key' | 'code'>): string[] {
  const { key } = e;
  if (LATIN_LETTER.test(key)) return [key.toUpperCase()];
  const physical = codeKey(e.code ?? '');
  if (key === ' ') return ['Space'];
  if (key.length !== 1) {
    return key === 'Dead' || key === 'Unidentified' ? (physical ? [physical] : []) : [key];
  }
  return [...new Set([SHIFTED[key] ?? key, ...(physical ? [physical] : [])])];
}

interface ParsedCombo {
  mod: boolean;
  alt: boolean;
  shift: boolean;
  key: string;
}

function parseCombo(combo: string): ParsedCombo | null {
  const parts = combo.split('+');
  // `Mod++` splits into an empty last part: the key is the plus itself.
  const key = combo.endsWith('+') ? '+' : parts.pop();
  if (!key) return null;
  const modifiers = new Set(parts.filter(Boolean));
  if ([...modifiers].some(name => !['Mod', 'Alt', 'Shift'].includes(name))) return null;
  return { mod: modifiers.has('Mod'), alt: modifiers.has('Alt'), shift: modifiers.has('Shift'), key };
}

/** The combination [e] presses, or null when it is only a modifier or is AltGr typing a character. */
export function comboFromEvent(e: KeyboardEvent): string | null {
  if (e.isComposing || e.getModifierState?.('AltGraph')) return null;
  if (['Control', 'Meta', 'Alt', 'Shift', 'AltGraph', 'CapsLock'].includes(e.key)) return null;
  const [key] = eventKeys(e);
  if (!key) return null;
  return [(e.ctrlKey || e.metaKey) && 'Mod', e.altKey && 'Alt', e.shiftKey && 'Shift', key].filter(Boolean).join('+');
}

export type RebindResult =
  | { ok: true }
  | { ok: false; reason: 'needs-modifier' | 'reserved' }
  | { ok: false; reason: 'in-use'; other: ShortcutId }
  | { ok: false; reason: 'fixed'; other: FixedShortcutId };

function fixedOwner(combo: string): FixedShortcutId | null {
  return FIXED_SHORTCUTS.find(({ combos }) => combos.includes(combo))?.id ?? null;
}

/** The combinations in effect for [overrides], which may hold anything a file can hold. */
function effective(overrides: Readonly<Record<string, string>>, except?: ShortcutId): Map<ShortcutId, string> {
  return new Map(SHORTCUTS.filter(({ id }) => id !== except).map(({ id, combo }) => [id, overrides[id] ?? combo]));
}

/** Whether [id] may take [combo], given the bindings in [overrides]. */
export function validateRebind(id: ShortcutId, combo: string, overrides: Readonly<Record<string, string>>): RebindResult {
  const parsed = parseCombo(combo);
  if (!parsed || (!parsed.mod && !parsed.alt && !/^F([1-9]|1[0-2])$/.test(parsed.key))) {
    return { ok: false, reason: 'needs-modifier' };
  }
  const fixed = fixedOwner(combo);
  if (fixed) return { ok: false, reason: 'fixed', other: fixed };
  if (EDITING_KEYS.has(combo)) return { ok: false, reason: 'reserved' };
  for (const [other, taken] of effective(overrides, id)) {
    if (taken === combo) return { ok: false, reason: 'in-use', other };
  }
  return { ok: true };
}

/**
 * What the file asks for, kept only where it holds up: a hand-edited entry naming an unknown action,
 * a key that cannot be bound or one that is taken stays out, and that action keeps its default.
 */
function sanitize(stored: unknown): Record<string, string> {
  const kept: Record<string, string> = {};
  if (!stored || typeof stored !== 'object') return kept;
  for (const [id, combo] of Object.entries(stored)) {
    if (!DEFAULTS.has(id as ShortcutId) || typeof combo !== 'string') continue;
    if (validateRebind(id as ShortcutId, combo, kept).ok) kept[id] = combo;
  }
  return kept;
}

let overrides: Record<string, string> = {};
let combos = effective(overrides);
let parsedCombos = parseAll(combos);
let capturing = false;
let version = 0;
const listeners = new Set<() => void>();

function parseAll(all: ReadonlyMap<ShortcutId, string>): Map<ShortcutId, ParsedCombo | null> {
  return new Map([...all].map(([id, combo]) => [id, parseCombo(combo)]));
}

/** Take the bindings from the settings. */
export function setShortcutOverrides(stored: unknown): void {
  const next = sanitize(stored);
  if (JSON.stringify(next) === JSON.stringify(overrides)) return;
  overrides = next;
  combos = effective(overrides);
  parsedCombos = parseAll(combos);
  version += 1;
  for (const listener of listeners) listener();
}

/**
 * While Settings waits for the keys of a new binding, nothing answers them. Its own listener could
 * stop only the listeners registered after it, and the app's capture-phase ones were there first.
 */
export function setShortcutCapturing(value: boolean): void {
  capturing = value;
}

export function shortcutCombo(id: ShortcutId): string {
  return combos.get(id) ?? DEFAULTS.get(id)!;
}

export function isDefaultCombo(id: ShortcutId): boolean {
  return shortcutCombo(id) === DEFAULTS.get(id);
}

export function defaultCombo(id: ShortcutId): string {
  return DEFAULTS.get(id)!;
}

/** Whether a key event is the binding for [id] right now. */
export function shortcutMatches(id: ShortcutId, e: KeyboardEvent): boolean {
  if (capturing || e.isComposing || e.getModifierState?.('AltGraph')) return false;
  const combo = parsedCombos.get(id);
  if (!combo) return false;
  return (e.ctrlKey || e.metaKey) === combo.mod
    && e.altKey === combo.alt
    && e.shiftKey === combo.shift
    && eventKeys(e).includes(combo.key);
}

/** An arrow key is drawn as the arrow on it on every system: `ArrowDown` is the browser's name for it. */
const ARROWS: Readonly<Record<string, string>> = { ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→' };
const MAC_KEYS: Readonly<Record<string, string>> = { ...ARROWS, Backspace: '⌫', Enter: '↩', Tab: '⇥' };

/** [combo] as written on screen: `Ctrl+Shift+N`, or `⌘⇧N` on a Mac. */
export function comboLabel(combo: string): string {
  const parsed = parseCombo(combo);
  if (!parsed) return combo;
  if (isMac()) {
    return `${parsed.mod ? '⌘' : ''}${parsed.alt ? '⌥' : ''}${parsed.shift ? '⇧' : ''}${MAC_KEYS[parsed.key] ?? parsed.key}`;
  }
  return [parsed.mod && 'Ctrl', parsed.alt && 'Alt', parsed.shift && 'Shift', ARROWS[parsed.key] ?? parsed.key].filter(Boolean).join('+');
}

export function shortcutLabel(id: ShortcutId): string {
  return comboLabel(shortcutCombo(id));
}

/** The binding for `aria-keyshortcuts`, which names both of the keys `Mod` stands for. */
export function shortcutAria(id: ShortcutId): string {
  const parsed = parseCombo(shortcutCombo(id));
  if (!parsed) return '';
  const rest = [parsed.alt && 'Alt', parsed.shift && 'Shift', parsed.key].filter(Boolean).join('+');
  return parsed.mod ? `Control+${rest} Meta+${rest}` : rest;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Re-render when a binding changes; returns the changing version, for a dependency list. */
export function useShortcutsVersion(): number {
  return useSyncExternalStore(subscribe, () => version);
}

/** {@link shortcutLabel} for a component, kept current when the binding changes. */
export function useShortcutLabel(id: ShortcutId): string {
  useShortcutsVersion();
  return shortcutLabel(id);
}
