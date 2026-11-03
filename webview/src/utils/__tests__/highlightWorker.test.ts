import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { runHighlightJob, type HighlightRequest } from '../highlightCore';

/**
 * Stands in for the browser's Worker. By default it does what `highlight.worker.ts` does, with the
 * same job function and a real structured clone, so the tokens a block receives are what a worker
 * would send. `behaviour` makes it fail the ways a real one can.
 */
type Behaviour = 'works' | 'refused' | 'failsToLoad' | 'diesOnJob' | 'hangs' | 'jobFails';
let behaviour: Behaviour = 'works';
let spawned: FakeWorker[] = [];

class FakeWorker {
  onmessage: ((event: MessageEvent) => void) | null = null;
  onerror: ((event: unknown) => void) | null = null;
  onmessageerror: ((event: unknown) => void) | null = null;
  terminated = false;
  jobs: HighlightRequest[] = [];
  constructor() {
    if (behaviour === 'refused') throw new DOMException('Refused by the content policy', 'SecurityError');
    spawned.push(this);
    if (behaviour === 'failsToLoad') queueMicrotask(() => this.onerror?.({}));
  }
  postMessage(request: HighlightRequest) {
    this.jobs.push(request);
    if (behaviour === 'hangs' || behaviour === 'failsToLoad') return;
    if (behaviour === 'diesOnJob') {
      queueMicrotask(() => this.onerror?.({}));
      return;
    }
    if (behaviour === 'jobFails') {
      queueMicrotask(() => this.onmessage?.({ data: { id: request.id, error: 'no grammar' } } as MessageEvent));
      return;
    }
    const { id, ...job } = request;
    void runHighlightJob(job as never).then((result) => {
      if (!this.terminated) this.onmessage?.({ data: structuredClone({ id, result }) } as MessageEvent);
    });
  }
  terminate() {
    this.terminated = true;
  }
}

async function load() {
  vi.resetModules();
  const plugin = await import('../codePlugin');
  const pool = await import('../highlightPool');
  return { ...plugin, ...pool };
}

const ask = (code: Awaited<ReturnType<typeof load>>['code'], source: string, language = 'typescript') =>
  new Promise<ReturnType<typeof code.highlight>>((resolve) => {
    const immediate = code.highlight({ code: source, language, themes: ['github-light', 'github-dark'] } as never, resolve);
    if (immediate) resolve(immediate);
  });

beforeEach(() => {
  behaviour = 'works';
  spawned = [];
  vi.stubGlobal('Worker', FakeWorker);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('highlighting on a worker', () => {
  it('colours a block larger than the main thread may touch, on the worker', async () => {
    const { code, MAX_HIGHLIGHT_CHARACTERS, MAX_WORKER_HIGHLIGHT_CHARACTERS } = await load();
    const source = 'const answer = 42;\n'.repeat(Math.ceil((MAX_HIGHLIGHT_CHARACTERS + 1) / 19));
    expect(source.length).toBeGreaterThan(MAX_HIGHLIGHT_CHARACTERS);
    expect(source.length).toBeLessThan(MAX_WORKER_HIGHLIGHT_CHARACTERS);
    const callback = vi.fn();
    expect(code.highlight({ code: source, language: 'typescript' } as never, callback)).toBeNull();
    await vi.waitFor(() => expect(callback).toHaveBeenCalledOnce(), { timeout: 15_000 });
    const result = callback.mock.calls[0][0];
    expect(result.tokens[0].length).toBeGreaterThan(1);
    expect(result.tokens[0].find((token: { content: string }) => token.content === 'const').htmlStyle['--shiki-modern']).toBe('#FFB59E');
    expect(spawned).toHaveLength(1);
  }, 20_000);

  it('answers a block it has coloured at once, so a redraw does not flash plain', async () => {
    const { code } = await load();
    await ask(code, 'const a = 1;');
    const immediate = code.highlight({ code: 'const a = 1;', language: 'typescript' } as never, vi.fn());
    expect(immediate?.tokens[0].length).toBeGreaterThan(1);
    expect(spawned[0].jobs).toHaveLength(1);
  });

  it('asks once for two blocks with the same source', async () => {
    const { code } = await load();
    const both = await Promise.all([ask(code, 'const twin = 1;'), ask(code, 'const twin = 1;')]);
    expect(both[0]?.tokens[0].length).toBeGreaterThan(1);
    expect(both[1]).toBe(both[0]);
    expect(spawned.flatMap((worker) => worker.jobs)).toHaveLength(1);
  });

  it('leaves a block over the worker budget plain, with no work and every byte untouched', async () => {
    const { code, highlightTokens, MAX_WORKER_HIGHLIGHT_CHARACTERS, MAX_WORKER_HIGHLIGHT_LINE_CHARACTERS } = await load();
    for (const source of ['x\n'.repeat(MAX_WORKER_HIGHLIGHT_CHARACTERS), 'x'.repeat(MAX_WORKER_HIGHLIGHT_LINE_CHARACTERS + 1)]) {
      const callback = vi.fn();
      const options = { code: source, language: 'typescript' } as never;
      expect(code.highlight(options, callback)).toBeNull();
      await expect(highlightTokens(source, 'typescript')).resolves.toBeNull();
      expect(callback).not.toHaveBeenCalled();
    }
    expect(spawned).toHaveLength(0);
  });

  it('brings the file viewer off the main thread too', async () => {
    const { highlightSource } = await load();
    const html = await highlightSource('const a = 1;\nconst b = 2;', 'typescript', false);
    expect(html).toContain('class="line"');
    expect(html).not.toContain('\n');
    expect(spawned[0].jobs[0]).toMatchObject({ kind: 'html', dark: false });
  });

  it('gives an idle pool its memory back and starts again when asked', async () => {
    const { code, IDLE_MS } = await load();
    await ask(code, 'const idle = 1;');
    vi.useFakeTimers();
    await ask(code, 'const idle2 = 2;').catch(() => undefined);
    vi.advanceTimersByTime(IDLE_MS + 1);
    expect(spawned[0].terminated).toBe(true);
    vi.useRealTimers();
    const again = await ask(code, 'const idle3 = 3;');
    expect(again?.tokens[0].length).toBeGreaterThan(1);
    expect(spawned).toHaveLength(2);
  }, 20_000);
});

describe('a worker that fails falls back, never to a blank block', () => {
  const failures: Behaviour[] = ['refused', 'failsToLoad', 'diesOnJob', 'jobFails'];

  it.each(failures)('colours on the main thread when the worker %s', async (how) => {
    behaviour = how;
    const { code } = await load();
    const result = await ask(code, `const fallback = '${how}';`);
    expect(result?.tokens[0].length).toBeGreaterThan(1);
  }, 20_000);

  it.each(failures)('the viewer still gets its HTML when the worker %s', async (how) => {
    behaviour = how;
    const { highlightSource } = await load();
    expect(await highlightSource('const a = 1;', 'typescript', true)).toContain('class="line"');
  }, 20_000);

  it('settles a block too large for the main thread as plain text when the worker dies', async () => {
    behaviour = 'diesOnJob';
    const { highlightTokens, MAX_HIGHLIGHT_CHARACTERS } = await load();
    const large = 'const a = 1;\n'.repeat(Math.ceil((MAX_HIGHLIGHT_CHARACTERS + 1) / 13));
    await expect(highlightTokens(large, 'typescript')).resolves.toBeNull();
  });

  it('stops asking after failures in a row and goes on synchronously, as it always did', async () => {
    behaviour = 'diesOnJob';
    const { code, highlightWorkerAvailable } = await load();
    await ask(code, 'const one = 1;');
    await ask(code, 'const two = 2;');
    expect(highlightWorkerAvailable()).toBe(false);
    const count = spawned.length;
    const immediate = code.highlight({ code: 'const three = 3;', language: 'typescript' } as never, vi.fn());
    expect(immediate?.tokens[0].length).toBeGreaterThan(1);
    expect(spawned).toHaveLength(count);
  }, 20_000);

  it('lets a worker that dies once recover: an answer clears the count', async () => {
    const { code, highlightWorkerAvailable } = await load();
    behaviour = 'diesOnJob';
    await ask(code, 'const one = 1;');
    expect(highlightWorkerAvailable()).toBe(true);
    behaviour = 'works';
    await ask(code, 'const two = 2;');
    behaviour = 'diesOnJob';
    await ask(code, 'const three = 3;');
    expect(highlightWorkerAvailable()).toBe(true);
  }, 20_000);

  it('ends a worker that hangs and keeps that block plain, without freezing the main thread on it', async () => {
    behaviour = 'hangs';
    vi.useFakeTimers();
    const { highlightTokens, JOB_TIMEOUT_MS } = await load();
    const pending = highlightTokens('const stuck = 1;', 'typescript');
    await vi.advanceTimersByTimeAsync(JOB_TIMEOUT_MS + 1);
    await expect(pending).resolves.toBeNull();
    expect(spawned[0].terminated).toBe(true);
  });

  it('keeps the other worker going while one is stuck', async () => {
    const { code } = await load();
    behaviour = 'hangs';
    void ask(code, 'const stuck = 1;');
    behaviour = 'works';
    const result = await ask(code, 'const free = 2;');
    expect(result?.tokens[0].length).toBeGreaterThan(1);
    expect(spawned).toHaveLength(2);
  }, 20_000);
});
