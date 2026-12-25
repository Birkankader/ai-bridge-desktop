/** What voice control's messages carry; the core's `voice_control` module writes them. */

export type VoicePhase = 'idle' | 'thinking' | 'acting' | 'asking' | 'paused' | 'yielding' | 'waiting' | 'recording' | 'learning';

/** One step as the app tells it: what is done, and what to or with. */
export interface VoiceStep {
  do?: string;
  target?: string;
  text?: string;
  keys?: string;
  direction?: string;
  url?: string;
  command?: string;
  seconds?: number;
}

export interface VoiceLogEntry {
  id: number;
  kind: 'you' | 'did' | 'said' | 'error' | 'note' | 'check';
  text?: string;
  code?: string;
  step?: VoiceStep;
  /** The user heard this already, in the live model's own voice. */
  spoken?: boolean;
  /** What a self check found. */
  parts?: VoiceCheck[];
}

/** One part of a self check; `detail` is what was found, or what is wrong. */
export interface VoiceCheck { part: 'hands' | 'hearing' | 'model' | 'live' | 'microphone'; ok: boolean; detail: string; ms: number }

export interface VoiceQuestion {
  id: number;
  /** `sends`, `pays`, `deletes`, …; `none` when the mode asks before every step. */
  effect: string;
  step: VoiceStep;
  /** Only a click answers yes. */
  clickOnly: boolean;
  window?: string | null;
}

/** A longer answer, shown in a window of its own beside the bar. */
export interface VoiceCard {
  id: number;
  title: string;
  /** Simple Markdown. */
  text: string;
  /** The model is still writing it. */
  writing: boolean;
}

export interface VoiceSession {
  phase: VoicePhase;
  command: string;
  step: VoiceStep | null;
  answer: string;
  log: VoiceLogEntry[];
  question: VoiceQuestion | null;
  queue: string[];
  held: boolean;
  dictating: boolean;
  learning: { name: string; steps: number } | null;
  numbered: boolean;
  /** What is looked out for while the user works. */
  watching: string | null;
  /** The title of the only window that may be used. */
  oneWindow: string | null;
  card: VoiceCard | null;
  /** The tokens the model used since the bar opened. */
  tokens: number;
  /** What they cost by the user's prices; null while they gave none. */
  cost: number | null;
}

export interface VoiceState {
  open: boolean;
  session: VoiceSession | null;
  speechReady: boolean;
  speechLocal: boolean;
  /** The model that reads speech on this computer: the chosen one, else the one that suits the user. */
  speechModel: SpeechModelName;
  /** Speech goes to a model that hears it. */
  live: boolean;
}

export type VoiceMode = 'act' | 'confirm' | 'show' | 'dry';
export const VOICE_MODES: readonly VoiceMode[] = ['act', 'confirm', 'show', 'dry'];
export const VOICE_SKINS = ['app', 'dark', 'light', 'colour'] as const;
export const VOICE_PLACES = ['top-left', 'top', 'top-right', 'bottom-left', 'bottom', 'bottom-right'] as const;
export const MARK_SIZES = ['small', 'normal', 'large'] as const;
export const MARK_COLOURS = ['orange', 'blue', 'green', 'pink'] as const;
export const MOUSE_LEVELS = ['low', 'normal', 'high'] as const;
/** `turkish` knows only Turkish; the others are Whisper models. */
export type SpeechModelName = 'turkish' | 'base' | 'small' | 'turbo';

/** Something to remember; with `app`, the process of a program, only while that is in front. */
export interface VoiceMemory { id: string; text: string; app?: string; createdAt: string }
export interface VoiceRoutine { id: string; name: string; commands: string[]; steps: VoiceStep[]; createdAt: string }

export interface VoiceConfig {
  mode: VoiceMode;
  profileId: string | null;
  model: string | null;
  /** The profile of the live model; null is `profileId`'s. */
  liveProfileId: string | null;
  /** The model that hears the user and sees the screen itself; empty is none. */
  liveModel: string;
  language: string;
  speech: 'auto' | 'provider' | 'local';
  /** `auto` leaves it to the app (`VoiceState.speechModel`). */
  localModel: SpeechModelName | 'auto';
  shortcut: string;
  speak: boolean;
  wakeWord: string;
  instructions: string;
  resumeAfterUser: boolean;
  pace: 'fast' | 'calm';
  confirmByVoice: boolean;
  /** Three claps stop what runs. */
  clapStop: boolean;
  skin: typeof VOICE_SKINS[number];
  place: typeof VOICE_PLACES[number];
  markSize: typeof MARK_SIZES[number];
  markColour: typeof MARK_COLOURS[number];
  /** The microphone's name; empty is the system's own choice. */
  microphone: string;
  mouseSensitivity: typeof MOUSE_LEVELS[number];
  /** The screen to look at, counted from 1; 0 is the one the window in front is on. */
  display: number;
  /** How many tokens the model may use while the bar is open; 0 is no limit. */
  tokenLimit: number;
  /** What a million tokens cost, read and written, in the currency of the user's provider; 0 is not known. */
  priceRead: number;
  priceWritten: number;
  /** How much the model may cost while the bar is open, in the same currency; 0 is no limit. */
  costLimit: number;
  memories: VoiceMemory[];
  routines: VoiceRoutine[];
}

export interface SpeechEngine {
  /** False where there is no engine for this computer. */
  available: boolean;
  /** `size` is of everything a model works with, its engine included. A `kept` one the app downloads by itself. */
  models: { name: SpeechModelName; size: number; installed: boolean; kept?: boolean }[];
  installing: { model: SpeechModelName; done: number; total: number } | null;
  error: string | null;
}

export interface VoiceHistoryEntry { at: string; text: string; outcome: string; answer: string }

export interface VoiceSettings {
  config: VoiceConfig;
  /** Set when the file could not be read, so the defaults are used. */
  notice: string | null;
  state: VoiceState;
  history: VoiceHistoryEntry[];
  speech: SpeechEngine;
  shortcutError?: string | null;
}
