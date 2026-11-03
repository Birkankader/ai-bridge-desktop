import { runHighlightJob, type HighlightAnswer, type HighlightRequest } from './highlightCore';

// One job at a time: the pool sends the next only after this one has answered.
self.addEventListener('message', (event: MessageEvent<HighlightRequest>) => {
  const { id, ...job } = event.data;
  void runHighlightJob(job as Parameters<typeof runHighlightJob>[0]).then(
    (result): HighlightAnswer => ({ id, result }),
    (error: unknown): HighlightAnswer => ({ id, error: error instanceof Error ? error.message : String(error) }),
  ).then((answer) => self.postMessage(answer));
});
