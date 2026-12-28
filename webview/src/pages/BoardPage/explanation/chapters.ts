import type {
  BitbucketExplanation,
  BitbucketExplanationPart,
  BitbucketExplanationView,
  ExplanationChoice,
  ExplanationFlow,
  ExplanationPlace,
} from '@/shared';
import type { PullRequestRef } from '../useWork';

/**
 * What the explanation page shows, worked out from what the core sent: its chapters in reading
 * order, how long each takes, and what the reader has done so far. No React and no requests here.
 */

export type ChapterState = 'ready' | 'writing' | 'waiting' | 'missing';

export interface Chapter {
  /** Stable while the explanation is: `overview`, `concepts`, `flow:<name>`, `decisions`, `quiz`. */
  id: string;
  part: BitbucketExplanationPart;
  state: ChapterState;
  /** A flow's own name; the other chapters are named by the page. */
  name?: string;
  flow?: ExplanationFlow;
  /** Whole minutes, at least one; absent until the chapter is written. */
  minutes?: number;
  /** Why it is missing, as the core said it. */
  reason?: string;
}

/** Prose is read at about this many words a minute, and code far slower. */
const WORDS_A_MINUTE = 190;
const CODE_LINES_A_MINUTE = 40;

/** How long [value] takes to read: every text in it, and its code by the line. */
export function minutesOf(value: unknown): number {
  let words = 0;
  let lines = 0;
  const walk = (node: unknown) => {
    if (typeof node === 'string') words += node.split(/\s+/).filter(Boolean).length;
    else if (Array.isArray(node)) node.forEach(walk);
    else if (node && typeof node === 'object') {
      const place = node as Partial<ExplanationPlace>;
      if (Array.isArray(place.lines) && typeof place.path === 'string') {
        lines += place.lines.length;
        walk(place.notes);
        return;
      }
      Object.values(node).forEach(walk);
    }
  };
  walk(value);
  return Math.max(1, Math.round(words / WORDS_A_MINUTE + lines / CODE_LINES_A_MINUTE));
}

/** The chapters to list. None before the overview is there, and none that would open on nothing. */
export function chaptersOf(view: BitbucketExplanationView | null | undefined): Chapter[] {
  const explanation = view?.explanation;
  const parts = explanation?.parts;
  if (!view || !explanation || !parts?.overview) return [];
  const running = view.state === 'explaining';
  const wanted = new Set<BitbucketExplanationPart>(running ? view.wanted ?? ['concepts', 'flows', 'decisions', 'quiz'] : []);
  const missing = explanation.missing ?? {};
  /** What stands in for a part that is not written, or null when there is nothing to say of it. */
  const absent = (part: BitbucketExplanationPart): Pick<Chapter, 'state' | 'reason'> | null => {
    if (wanted.has(part)) return { state: view.step === part ? 'writing' : 'waiting' };
    return missing[part] === undefined ? null : { state: 'missing', reason: missing[part] };
  };
  const chapters: Chapter[] = [{ id: 'overview', part: 'overview', state: 'ready', minutes: minutesOf(parts.overview) }];
  const add = (part: BitbucketExplanationPart, written: unknown, holds: boolean) => {
    if (written !== undefined) {
      if (holds) chapters.push({ id: part, part, state: 'ready', minutes: minutesOf(written) });
      return;
    }
    const why = absent(part);
    if (why) chapters.push({ id: part, part, ...why });
  };

  add('concepts', parts.concepts, (parts.concepts?.concepts.length ?? 0) > 0);

  const written = parts.flows?.flows ?? [];
  const named = parts.overview.flows ?? [];
  const names = [...new Set([...named.map(flow => flow.name), ...written.map(flow => flow.name)])];
  for (const name of names) {
    const flow = written.find(each => each.name === name);
    if (flow) {
      chapters.push({ id: `flow:${name}`, part: 'flows', state: 'ready', name, flow, minutes: minutesOf(flow) });
      continue;
    }
    const why = absent('flows');
    if (why) chapters.push({ id: `flow:${name}`, part: 'flows', name, ...why });
  }

  const decisions = parts.decisions;
  add('decisions', decisions, Boolean(decisions?.decisions?.length || decisions?.risks?.length || decisions?.questions?.length));
  const quiz = parts.quiz;
  add('quiz', quiz, Boolean(quiz?.questions?.length || quiz?.tasks?.length));
  return chapters;
}

/** Where the reader stands, in the words the model is told and by which their questions are kept. */
export function placeOf(chapter: Chapter, step?: { number: number; title: string }): string {
  const base = chapter.part === 'flows' ? `flow › ${chapter.name}` : chapter.id;
  return step ? `${base} › step ${step.number}: ${step.title}` : base;
}

/** The questions asked in [chapter]. One whose chapter is gone (a new explanation) is shown with the overview. */
export function questionsAt(explanation: BitbucketExplanation, chapter: Chapter, chapters: Chapter[]) {
  const at = (place: string, each: Chapter) => place === placeOf(each) || place.startsWith(`${placeOf(each)} › `);
  return (explanation.questions ?? []).filter(question => {
    const home = chapters.find(each => at(question.place ?? '', each)) ?? chapters[0];
    return home?.id === chapter.id;
  });
}

/* ---------- The quiz ---------- */

/** A small, even hash, so an order made with it is the same every time. */
function hashOf(text: string): number {
  let hash = 2166136261;
  for (let index = 0; index < text.length; index += 1) {
    hash = Math.imul(hash ^ text.charCodeAt(index), 16777619);
  }
  // The last round spreads texts that differ only at their end.
  hash = Math.imul(hash ^ (hash >>> 15), 2246822507);
  return (hash ^ (hash >>> 13)) >>> 0;
}

/** The options in an order of their own: a model likes to put the right one first. The same on every visit. */
export function shuffledOptions(question: Pick<ExplanationChoice, 'question' | 'options'>) {
  return question.options
    .map((option, index) => ({ option, index, rank: hashOf(`${question.question}\u0000${option.text}`) }))
    .sort((left, right) => left.rank - right.rank || left.index - right.index)
    .map(({ option, index }) => ({ ...option, index }));
}

/* ---------- What the reader has done ---------- */

export type QuizAnswer =
  | { picked: number }
  | { text: string; verdict?: 'right' | 'partly' | 'wrong'; feedback?: string; shown?: boolean };

export interface Progress {
  /** The ids of the chapters the reader went through. */
  read: string[];
  /** Answers by the question's own text: a new explanation asks other questions. */
  answers: Record<string, QuizAnswer>;
  /** The steps of a flow that were opened, by the chapter's id. */
  steps: Record<string, number[]>;
  at: number;
}

const PROGRESS_KEY = 'aibridge:explanationProgress';
/** How many pull requests' progress is kept. */
const PROGRESS_KEPT = 60;
const NO_PROGRESS: Progress = { read: [], answers: {}, steps: {}, at: 0 };

function readAll(): Record<string, Progress> {
  try {
    const value = JSON.parse(localStorage.getItem(PROGRESS_KEY) ?? '{}') as unknown;
    return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, Progress> : {};
  } catch {
    return {};
  }
}

function writeAll(all: Record<string, Progress>) {
  const newest = Object.entries(all).sort((left, right) => (right[1].at ?? 0) - (left[1].at ?? 0)).slice(0, PROGRESS_KEPT);
  try {
    localStorage.setItem(PROGRESS_KEY, JSON.stringify(Object.fromEntries(newest)));
  } catch {
    // A full or closed store loses the marks, not the explanation.
  }
}

export function readProgress(key: string): Progress {
  const kept = readAll()[key];
  return {
    read: Array.isArray(kept?.read) ? kept.read : [],
    answers: kept?.answers && typeof kept.answers === 'object' ? kept.answers : {},
    steps: kept?.steps && typeof kept.steps === 'object' ? kept.steps : {},
    at: kept?.at ?? 0,
  };
}

export function writeProgress(key: string, progress: Progress) {
  writeAll({ ...readAll(), [key]: { ...progress, at: Date.now() } });
}

/** A new explanation is read from the start. */
export function forgetProgress(key: string): Progress {
  const all = readAll();
  delete all[key];
  writeAll(all);
  return NO_PROGRESS;
}

/* ---------- A pull request named by hand ---------- */

/** What the search field holds when it names one pull request: its page's address, or `PRJ/app#12`. */
export function pullRequestNamed(text: string, server: string | null): PullRequestRef | null {
  const said = text.trim();
  if (/^https?:\/\//i.test(said)) {
    let address: URL;
    try { address = new URL(said); } catch { return null; }
    if (server) {
      try { if (new URL(server).host.toLowerCase() !== address.host.toLowerCase()) return null; } catch { return null; }
    }
    const found = /\/(projects|users)\/([^/]+)\/repos\/([^/]+)\/pull-requests\/(\d{1,9})(?:\/|$)/i.exec(address.pathname);
    if (!found) return null;
    // A user's own repositories are the project `~name` in Bitbucket's API.
    return refFrom(`${found[1].toLowerCase() === 'users' ? '~' : ''}${decodeURIComponent(found[2])}`, decodeURIComponent(found[3]), found[4]);
  }
  const short = /^(~?[\w.-]+)\/([\w.-]+)\s*[#/]\s*(\d{1,9})$/.exec(said);
  return short ? refFrom(short[1], short[2], short[3]) : null;
}

function refFrom(projectKey: string, slug: string, id: string): PullRequestRef | null {
  const number = Number(id);
  return number > 0 ? { projectKey, slug, id: number } : null;
}

/** `PRJ/app/7`, as the core keys an explanation, back into a pull request. */
export function refOfKey(key: string): PullRequestRef | null {
  const parts = key.split('/');
  return parts.length === 3 ? refFrom(parts[0], parts[1], parts[2]) : null;
}
