import type { CanvasKind } from '@/shared';
import type { NativeToolProjection } from '@/types';

/** The canvas tools whose finished call is drawn as the document it wrote. */
export const CANVAS_WRITE_TOOLS = new Set(['canvas_write', 'canvas_edit']);

export interface CanvasCardFacts {
  id: string;
  title: string;
  kind: CanvasKind;
  version: number;
}

function objectOf(value: unknown): Record<string, unknown> | null {
  if (typeof value === 'string') {
    try {
      return objectOf(JSON.parse(value));
    } catch {
      return null;
    }
  }
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null;
}

/**
 * The document a finished `canvas_write` or `canvas_edit` saved, from its result (and, for a call
 * an older release recorded without a title, its arguments). Null while it runs, when it failed or
 * was declined: such a call stays an ordinary step.
 */
export function canvasCardFacts(tool: NativeToolProjection): CanvasCardFacts | null {
  if (!CANVAS_WRITE_TOOLS.has(tool.name) || tool.status !== 'done' || tool.isError) return null;
  const result = objectOf(tool.result);
  if (!result || result.status !== 'saved' || typeof result.id !== 'string') return null;
  const args = tool.arguments ?? {};
  const kind = [result.kind, args.kind].find((value): value is CanvasKind => value === 'markdown' || value === 'code' || value === 'html') ?? 'markdown';
  const title = [result.title, args.title].find((value): value is string => typeof value === 'string' && value.trim() !== '') ?? '';
  return { id: result.id, title, kind, version: typeof result.version === 'number' ? result.version : 1 };
}
