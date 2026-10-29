import type { HarnessId } from '@/shared';
import { NativeMcpPanel } from '@/components/NativeMcp';
import { McpModal } from './index';

interface Props { runtime: HarnessId; embedded?: boolean; onClose: () => void }

/** Mount only the selected runtime: Claude MCP hooks must never run in native views. */
export function RuntimeMcpModal({ runtime, ...props }: Props) {
  return runtime === 'native' ? <NativeMcpPanel {...props} /> : <McpModal {...props} />;
}
