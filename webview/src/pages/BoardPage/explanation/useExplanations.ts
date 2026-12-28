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

/** What the page asks the core for. An explanation is written in the app's language. */
export function useExplanationActions(ref: PullRequestRef) {
  const { send } = useBridge();
  const client = useQueryClient();
  const { i18n } = useTranslation('board');
  const language = languageOf(i18n.language) ?? undefined;
  const { projectKey, slug, id } = ref;
  const named = useMemo(() => ({ projectKey, slug, id }), [projectKey, slug, id]);
  const keep = useCallback((view: BitbucketExplanationView | undefined) => {
    if (view?.key) client.setQueryData(explanationQueryKey(view.key), view);
  }, [client]);
  return useMemo(() => ({
    start: async (options: { focus?: string; parts?: BitbucketExplanationPart[] } = {}) => {
      const answer = await send<{ explanation: BitbucketExplanationView }>(MessageType.EXPLAIN_BITBUCKET_PULL_REQUEST, { ...named, language, ...options });
      keep(answer?.explanation);
    },
    stop: async () => { await send(MessageType.STOP_BITBUCKET_EXPLANATION, named); },
    remove: async () => {
      const answer = await send<{ explanation: BitbucketExplanationView }>(MessageType.DELETE_BITBUCKET_EXPLANATION, named);
      keep(answer?.explanation);
      void client.invalidateQueries({ queryKey: EXPLANATIONS_KEY });
    },
    ask: async (question: string, place: string) => {
      await send(MessageType.ASK_BITBUCKET_EXPLANATION, { ...named, language, question, place }, { timeout: ASK_TIMEOUT_MS });
    },
    judge: async (exercise: { question: string; expected: string; answer: string }) =>
      await send<{ verdict: Verdict; feedback: string }>(MessageType.ASK_BITBUCKET_EXPLANATION, { ...named, language, exercise }, { timeout: ASK_TIMEOUT_MS }),
    save: async (fileName: string, html: string) =>
      await send<ExportAnswer>(MessageType.EXPORT_BITBUCKET_EXPLANATION, { fileName, html }, { timeout: DIALOG_REQUEST_TIMEOUT_MS }),
  }), [client, keep, language, named, send]);
}
