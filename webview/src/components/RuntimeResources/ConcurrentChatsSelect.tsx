import { useState } from 'react';
import { Select } from '@/components/Select';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType } from '@/shared';
import { useRuntimeLabels } from './labels';

/** What the core takes: 1 to 16 (`tasks/limiter.rs`). */
const LIMITS = Array.from({ length: 16 }, (_, i) => ({ value: String(i + 1), label: String(i + 1) }));

/** How many chats may work at once: the same choice in the resources drawer and in Settings › Chat & notifications. */
export function ConcurrentChatsSelect({ limit, onSaved, onError }: {
  limit: number;
  onSaved(limit: number): void;
  /** Why the change was refused, or null when a new one starts. */
  onError(reason: string | null): void;
}) {
  const labels = useRuntimeLabels();
  const { send } = useBridgeContext();
  const [saving, setSaving] = useState(false);

  const change = async (next: number) => {
    setSaving(true);
    onError(null);
    try {
      await send(MessageType.SET_TASK_CONCURRENCY, { limit: next });
      onSaved(next);
    } catch (reason) {
      onError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  };

  return <Select ariaLabel={labels.limit} value={String(limit)} disabled={saving} searchable={false}
    onChange={(value) => { void change(Number(value)); }} options={LIMITS} />;
}
