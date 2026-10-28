import { BridgeClient } from '../bridge/BridgeClient';
import { MessageType, buildSessionPermissionUpdate, type Hunk, type AcceptedRange } from '@/shared';

export interface PermissionResponse { status: 'resolved' | 'held' }

/**
 * What became of a review answer sent with {@link ToolsApi.resolveDiff}.
 *
 * `answered`: the decision reached the CLI and the request is settled.
 * `held`: the file moved under the review, so the backend kept the request open
 * and sent nothing -- the reviewer has to refresh and answer again.
 */
export interface ResolveDiffResult { outcome: 'answered' | 'held' }

/**
 * The backend acknowledged a review answer with status `error`: it could not
 * hand the decision to the CLI (the session is gone), so nobody has been told.
 *
 * Its own class, not a plain Error, because the caller words it differently
 * from a request that failed outright. Both leave the review open; only this
 * one says the request itself reached the backend.
 */
export class AnswerNotDeliveredError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'AnswerNotDeliveredError';
  }
}

/**
 * The change behind a pending permission request, as the backend holds it.
 *
 * Mirrors the backend's stored preview rather than restating a subset, so the
 * two do not drift; fields this UI does not read yet are still carried.
 */
export interface DiffPreview {
  filePath: string;
  oldContent: string;
  newContent: string;
  toolName: string;
  /**
   * How the backend split this change. Typed rather than `unknown[]` because
   * the review screen offers one accept/reject control per entry — see
   * {@link Hunk}.
   */
  hunks: Hunk[];
  input?: Record<string, unknown>;
  sessionId?: string;
  controlRequestId?: string;
}

// Defined in shared/ alongside the hunks it is derived from, and re-exported
// here so the callers that already reach for it through this module are
// unchanged.
export type { AcceptedRange };

/**
 * Tools API module
 * Handles tool permissions and diff operations
 */
export class ToolsApi {
  constructor(private bridge: BridgeClient) {}

  private async answer(payload: Record<string, unknown>): Promise<PermissionResponse> {
    const response = await this.bridge.request<{ status?: string; error?: string }>(MessageType.TOOL_RESPONSE, payload);
    if (response?.status === 'error') throw new Error(response.error || 'Permission response failed');
    return { status: response?.status === 'held' ? 'held' : 'resolved' };
  }

  /**
   * Approve a tool use request
   */
  async approve(
    toolUseId: string,
    controlRequestId?: string,
    updatedInput?: Record<string, unknown>,
    sessionId?: string,
  ): Promise<PermissionResponse> {
    return this.answer({
      ...(sessionId && { sessionId }),
      toolUseId,
      approved: true,
      ...(controlRequestId && { controlRequestId }),
      ...(updatedInput && { updatedInput }),
    });
  }

  /**
   * Approve this request AND tell the CLI to stop asking about the tool for the
   * rest of the session (#393).
   *
   * Separate from {@link approve} because it is a different answer, not an
   * option on the same one: it changes what the CLI will do next, so a caller
   * has to mean it. The rules come from the shared builder rather than being
   * assembled here, so the chat prompt and the review sheet install the
   * same thing when the user picks the same option.
   */
  async approveForSession(
    toolUseId: string,
    toolName: string,
    controlRequestId?: string,
    updatedInput?: Record<string, unknown>,
    sessionId?: string,
  ): Promise<PermissionResponse> {
    return this.answer({
      ...(sessionId && { sessionId }),
      toolUseId,
      approved: true,
      updatedPermissions: buildSessionPermissionUpdate(toolName),
      ...(controlRequestId && { controlRequestId }),
      ...(updatedInput && { updatedInput }),
    });
  }

  /**
   * Deny a tool use request
   */
  async deny(toolUseId: string, controlRequestId?: string, reason?: string, sessionId?: string): Promise<PermissionResponse> {
    // A denial is the CLI's answer to a question it is blocked on, so nothing
    // here may stop the message being sent. A caller that wired this to a click
    // handler once passed React's MouseEvent as the reason; JSON.stringify threw
    // on it, the message never left, and the turn hung forever with the diff
    // still open. Types allow that (an argument to a `() => void` is legal), so
    // the guard is here, at the last point before the wire.
    const safeReason = typeof reason === 'string' && reason ? reason : undefined;
    return this.answer({
      ...(sessionId && { sessionId }),
      toolUseId,
      approved: false,
      ...(controlRequestId && { controlRequestId }),
      ...(safeReason && { reason: safeReason }),
    });
  }

  /**
   * Respond to a tool use request with custom result content
   */
  async respond(
    toolUseId: string,
    result: string,
    options?: {
      controlRequestId?: string;
      updatedInput?: Record<string, unknown>;
    },
  ): Promise<void> {
    await this.bridge.request(MessageType.TOOL_RESPONSE, {
      toolUseId,
      approved: true,
      result,
      ...(options?.controlRequestId && {
        controlRequestId: options.controlRequestId,
        updatedInput: options.updatedInput,
      }),
    });
  }

  /**
   * Reopen the review for a permission request still awaiting an answer, on
   * whichever surface that review belongs on.
   *
   * The webview does not choose the surface. It sends the id and the backend
   * decides, because only the backend knows which session the review belongs to
   * and only that session knows the working directory a project's setting is
   * merged for. Choosing here as well is what opened two surfaces for the same
   * edit at once (#359).
   *
   * Only the id travels: the contents are held backend-side for that request,
   * so what is shown is the text the backend diffed rather than something
   * reassembled here. A request already answered has no preview left, and the
   * backend treats that as nothing to do.
   *
   * The answer comes back so the caller can mount an overlay, which is the one
   * surface the backend cannot open on its own — the webview owns that screen.
   */
  async openReview(toolUseId: string): Promise<{ target?: string }> {
    const response = await this.bridge.request<{ target?: string }>(MessageType.OPEN_DIFF, {
      toolUseId,
    });
    return response ?? {};
  }

  /**
   * The change behind a pending permission request, for drawing the review
   * diff in the webview.
   *
   * Null once the request has been answered — the fetch lost a race with the
   * decision, which is not an error and leaves nothing to draw.
   */
  async getDiffPreview(toolUseId: string): Promise<DiffPreview | null> {
    const response = await this.bridge.request<{ preview: DiffPreview | null }>(
      MessageType.GET_DIFF_PREVIEW,
      { toolUseId },
    );
    return response?.preview ?? null;
  }

  /**
   * Answer a permission request from the review diff drawn here.
   *
   * The same message from every review surface, so they all settle a request
   * the same way. [editedContent] is the proposed side as the reviewer left it
   * and, when present, is what gets written (#305); omit it when they did not
   * edit, so an untouched review lets Claude's own call through.
   *
   * Rejects with {@link AnswerNotDeliveredError} when the backend acknowledged
   * the request but could not deliver the decision to the CLI. `request`
   * resolves such an ACK like any other, so without this check the caller would
   * treat the review as settled.
   *
   * Resolves `held` when the backend refused to answer because the file moved
   * under the review: that is an acknowledged request and NOT a settled one, so
   * the caller keeps the review open. An ACK that names no outcome (an older
   * backend) is an answered one.
   */
  async resolveDiff(params: {
    toolUseId: string;
    controlRequestId: string;
    sessionId: string;
    acceptedRanges: AcceptedRange[];
    editedContent?: string;
    /** Install the session rule alongside this approval (#393). */
    allowAllEditsThisSession?: boolean;
  }): Promise<ResolveDiffResult> {
    const response = await this.bridge.request<
      { status?: string; error?: string; outcome?: string } | undefined
    >(MessageType.RESOLVE_DIFF, { ...params });
    if (response?.status === 'error') {
      throw new AnswerNotDeliveredError(response.error || 'The answer could not be delivered');
    }
    return { outcome: response?.outcome === 'held' ? 'held' : 'answered' };
  }

  /**
   * Rebuild a pending review against the file as it is on disk right now
   * (#359).
   *
   * Used when the base has moved under an open review — either a save was
   * reported while it was being read, or the approval gate refused to answer
   * with stale content. The answer carries a fresh preview, so the surface
   * redraws from what is really there and an approval afterwards is stated
   * against it.
   *
   * `preview` is null when the proposal can no longer be stated against the
   * current file; `outcome` says which case that was.
   */
  async refreshDiffPreview(toolUseId: string): Promise<{
    outcome: 'refreshed' | 'unchanged' | 'unrebuildable' | 'unknown';
    reason?: 'no-longer-applies' | 'unreadable';
    preview: DiffPreview | null;
  }> {
    const response = await this.bridge.request(MessageType.REFRESH_DIFF_PREVIEW, { toolUseId });
    const payload = response as unknown as {
      outcome: 'refreshed' | 'unchanged' | 'unrebuildable' | 'unknown';
      reason?: 'no-longer-applies' | 'unreadable';
      preview: DiffPreview | null;
    };
    return {
      outcome: payload?.outcome ?? 'unknown',
      reason: payload?.reason,
      preview: payload?.preview ?? null,
    };
  }
}
