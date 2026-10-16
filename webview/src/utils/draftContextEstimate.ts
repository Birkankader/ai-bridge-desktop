import { injectIdeContext, type InjectIdeContextParams } from '@/hooks/ideContextTag';
import { estimateTextTokens } from '@/shared/context-preview';

/**
 * Estimate the draft text that can be sent: typed text, enabled editor hint and
 * attachment paths. File contents are not injected by the plugin. The preview
 * intentionally includes the current selection before send-time deduplication;
 * it cannot infer provider tool reads, image tokens or prior conversation usage.
 */
export function estimateDraftContextTokens(
  params: Omit<InjectIdeContextParams, 'lastInjected'> & { paths: string[] },
): number {
  const { content } = injectIdeContext({ ...params, lastInjected: null });
  const finalContent = params.paths.length ? `${params.paths.join('\n')}\n\n${content}` : content;
  return estimateTextTokens(finalContent);
}
