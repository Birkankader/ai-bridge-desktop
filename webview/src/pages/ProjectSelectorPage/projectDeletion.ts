import type { TFunction } from 'i18next';
import { HARNESS_LABELS, isHarnessId } from '@/shared';

/** What deleting a project would remove, as the core counted it (PREVIEW_DELETE_PROJECT). */
export interface ProjectDeletionPreview {
  /** The chats that go, per agent (`claude`, `opencode`, `deepseek`, `codex`). */
  chats: { agent: string; count: number }[];
  /** Records in the same storage folders that stay: another folder's, or of no known folder. */
  kept: number;
}

/** Reads the ACK of PREVIEW_DELETE_PROJECT; null when it is not one this page understands. */
export function readDeletionPreview(ack: unknown): ProjectDeletionPreview | null {
  if (!ack || typeof ack !== 'object') return null;
  const { status, chats, kept } = ack as { status?: unknown; chats?: unknown; kept?: unknown };
  if (status !== 'ok' || !Array.isArray(chats)) return null;
  const rows = chats.filter(
    (row): row is { agent: string; count: number } =>
      !!row && typeof row.agent === 'string' && typeof row.count === 'number',
  );
  return { chats: rows, kept: typeof kept === 'number' ? kept : 0 };
}

/**
 * The confirmation text: what is deleted, by agent and count, and what stays. Without a preview
 * (it could not be read) it says so; the delete still removes only the chats that name the folder.
 */
export function deletionMessage(
  t: TFunction,
  name: string,
  preview: ProjectDeletionPreview | null,
): string {
  const lines = [t('deleteConfirm.message', { name })];
  if (!preview) {
    lines.push(t('deleteConfirm.countUnknown'));
  } else if (preview.chats.length === 0) {
    lines.push(t('deleteConfirm.noChats'));
  } else {
    lines.push(t('deleteConfirm.chatsHeading'));
    for (const { agent, count } of preview.chats) {
      const label = isHarnessId(agent) ? HARNESS_LABELS[agent] : agent;
      lines.push(t('deleteConfirm.agentChats', { agent: label, count }));
    }
  }
  if (preview && preview.kept > 0) {
    lines.push(t('deleteConfirm.kept', { count: preview.kept }));
  }
  return lines.join('\n');
}
