import { useCallback, useEffect, useMemo } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import {
  MessageType,
  type BitbucketExplanationPart,
  type BitbucketExplanationSummary,
  type BitbucketExplanationView,
  type GitChangesExplanationAnswer,
  type GitChangesExplanationView,
  type GitChangesScope,
} from '@/shared';
import { reviewKey } from '../readiness';
import { languageOf } from '../StartWorkDialog';
import type { PullRequestRef } from '../useWork';

/** The core gives the model four minutes for an answer; the page waits a little longer than that. */
const ASK_TIMEOUT_MS = 5 * 60_000;

const EXPLANATIONS_KEY = [MessageType.GET_BITBUCKET_EXPLANATIONS];
const explanationQueryKey = (key: string) => [MessageType.GET_BITBUCKET_EXPLANATION, key.toLowerCase()];

/**
 * The explanation of one pull request, kept current: the core pushes the view at every part it
 * finishes, whichever window started the run, so nothing here asks again while it writes.
 */
export function useExplanation(ref: PullRequestRef) {
  const { send, subscribe, isConnected } = useBridge();
  const client = useQueryClient();
  const key = reviewKey(ref);
  const { projectKey, slug, id } = ref;
  useEffect(() => subscribe(MessageType.BITBUCKET_EXPLANATION_CHANGED, message => {
    const view = message.payload as BitbucketExplanationView | undefined;
    if (view?.key?.toLowerCase() === key.toLowerCase()) client.setQueryData(explanationQueryKey(key), view);
  }), [client, key, subscribe]);
  return useQuery({
    queryKey: explanationQueryKey(key),
    enabled: isConnected,
    retry: false,
    // Pushes are missed while no page listens, so a page that opens asks.
    refetchOnMount: 'always',
    queryFn: async () => (await send<{ explanation: BitbucketExplanationView }>(MessageType.GET_BITBUCKET_EXPLANATION, { projectKey, slug, id })).explanation,
  });
}

/** The explanations saved on this computer, the newest first. */
export function useExplanations(enabled: boolean) {
  const { send, subscribe, isConnected } = useBridge();
  const client = useQueryClient();
  useEffect(() => {
    if (!enabled) return undefined;
    return subscribe(MessageType.BITBUCKET_EXPLANATION_CHANGED, message => {
      const state = (message.payload as BitbucketExplanationView | undefined)?.state;
      if (state !== 'explaining') void client.invalidateQueries({ queryKey: EXPLANATIONS_KEY });
    });
  }, [client, enabled, subscribe]);
  return useQuery({
    queryKey: EXPLANATIONS_KEY,
    enabled: isConnected && enabled,
    retry: false,
    refetchOnMount: 'always',
    queryFn: async () => (await send<{ explanations: BitbucketExplanationSummary[] }>(MessageType.GET_BITBUCKET_EXPLANATIONS)).explanations ?? [],
  });
}

export type Verdict = 'right' | 'partly' | 'wrong';
type ExportAnswer = { status: 'saved'; path: string } | { status: 'cancelled' } | { status: 'error'; error: string };

/** What the page asks the core for, whatever it explains. */
export interface ExplanationActions {
  start: (options?: { focus?: string; parts?: BitbucketExplanationPart[] }) => Promise<void>;
  stop: () => Promise<void>;
  remove: () => Promise<void>;
  ask: (question: string, place: string) => Promise<void>;
  judge: (exercise: { question: string; expected: string; answer: string }) => Promise<{ verdict: Verdict; feedback: string }>;
  save: (fileName: string, html: string) => Promise<ExportAnswer>;
}

/** The messages of one kind of explanation. */
interface Messages { start: MessageType; stop: MessageType; remove: MessageType; ask: MessageType }

/**
 * `named` says which one, `keep` takes the view an answer carries. An explanation is written in the
 * app's language.
 */
function useActions<View>(messages: Messages, named: Record<string, unknown>, keep: (view: View | undefined) => void, removed?: () => void): ExplanationActions {
  const { send } = useBridge();
  const { i18n } = useTranslation('board');
  const language = languageOf(i18n.language) ?? undefined;
  return useMemo(() => ({
    start: async (options = {}) => {
      const answer = await send<{ explanation: View }>(messages.start, { ...named, language, ...options });
      keep(answer?.explanation);
    },
    stop: async () => { await send(messages.stop, named); },
    remove: async () => {
      const answer = await send<{ explanation: View }>(messages.remove, named);
      keep(answer?.explanation);
      removed?.();
    },
    ask: async (question, place) => {
      await send(messages.ask, { ...named, language, question, place }, { timeout: ASK_TIMEOUT_MS });
    },
    judge: async exercise => await send(messages.ask, { ...named, language, exercise }, { timeout: ASK_TIMEOUT_MS }),
    save: async (fileName, html) => await send(MessageType.EXPORT_EXPLANATION, { fileName, html }, { timeout: DIALOG_REQUEST_TIMEOUT_MS }),
  }), [keep, language, messages, named, removed, send]);
}

const PULL_REQUEST: Messages = {
  start: MessageType.EXPLAIN_BITBUCKET_PULL_REQUEST,
  stop: MessageType.STOP_BITBUCKET_EXPLANATION,
  remove: MessageType.DELETE_BITBUCKET_EXPLANATION,
  ask: MessageType.ASK_BITBUCKET_EXPLANATION,
};

export function useExplanationActions(ref: PullRequestRef): ExplanationActions {
  const client = useQueryClient();
  const { projectKey, slug, id } = ref;
  const named = useMemo(() => ({ projectKey, slug, id }), [projectKey, slug, id]);
  const keep = useCallback((view: BitbucketExplanationView | undefined) => {
    if (view?.key) client.setQueryData(explanationQueryKey(view.key), view);
  }, [client]);
  const removed = useCallback(() => { void client.invalidateQueries({ queryKey: EXPLANATIONS_KEY }); }, [client]);
  return useActions(PULL_REQUEST, named, keep, removed);
}

const CHANGES: Messages = {
  start: MessageType.EXPLAIN_GIT_CHANGES,
  stop: MessageType.STOP_GIT_CHANGES_EXPLANATION,
  remove: MessageType.DELETE_GIT_CHANGES_EXPLANATION,
  ask: MessageType.ASK_GIT_CHANGES_EXPLANATION,
};
const changesQueryKey = (folder: string) => [MessageType.GET_GIT_CHANGES_EXPLANATION, folder];

/** The explanation of what the branch `folder` is on holds, kept current as a pull request's is. */
export function useChangesExplanation(folder: string) {
  const { send, subscribe, isConnected } = useBridge();
  const client = useQueryClient();
  useEffect(() => subscribe(MessageType.GIT_CHANGES_EXPLANATION_CHANGED, message => {
    const view = message.payload as GitChangesExplanationView | undefined;
    client.setQueryData<GitChangesExplanationAnswer>(changesQueryKey(folder), known =>
      (known && view && known.explanation.key === view.key ? { ...known, explanation: view } : known));
  }), [client, folder, subscribe]);
  return useQuery({
    queryKey: changesQueryKey(folder),
    enabled: isConnected,
    retry: false,
    refetchOnMount: 'always',
    queryFn: async () => await send<GitChangesExplanationAnswer>(MessageType.GET_GIT_CHANGES_EXPLANATION, { workingDir: folder }),
  });
}

/** `scope` and `base` say what is compared when it is written as a whole; a part keeps what the rest has. */
export function useChangesExplanationActions(folder: string, scope: GitChangesScope, base: string | null): ExplanationActions {
  const client = useQueryClient();
  const named = useMemo(() => ({ workingDir: folder }), [folder]);
  const keep = useCallback((view: GitChangesExplanationView | undefined) => {
    if (!view?.key) return;
    client.setQueryData<GitChangesExplanationAnswer>(changesQueryKey(folder), known => known && { ...known, explanation: view });
  }, [client, folder]);
  const actions = useActions(CHANGES, named, keep);
  return useMemo(() => ({
    ...actions,
    start: async (options = {}) => {
      const compared = options.parts ? {} : { scope, base: scope === 'branch' && base ? base : undefined };
      await actions.start({ ...compared, ...options });
    },
  }), [actions, base, scope]);
}

/** Whether the files are still the ones that were explained; asked again when the window comes back. */
export function useChangesStillExplained(folder: string, written: string | undefined): boolean {
  const { send, isConnected } = useBridge();
  const { data } = useQuery({
    queryKey: [MessageType.CHECK_GIT_CHANGES_EXPLANATION, folder, written],
    enabled: isConnected && written !== undefined,
    retry: false,
    refetchOnMount: 'always',
    refetchOnWindowFocus: 'always',
    queryFn: async () => await send<{ current: boolean }>(MessageType.CHECK_GIT_CHANGES_EXPLANATION, { workingDir: folder }),
  });
  return data?.current !== false;
}
