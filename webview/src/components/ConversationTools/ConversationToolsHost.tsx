import { lazy, Suspense, useCallback, useEffect, useState } from 'react';
import { useChatHarness } from '@/hooks/useChatHarness';
import { useCliConfigOrNull } from '@/contexts/CliConfigContext';
import { useEngineCapabilities } from '@/hooks/useEngineCapabilities';

const Panel = lazy(() => import('./ConversationToolsPanel').then((module) => ({ default: module.ConversationToolsPanel })));
const Checkpoints = lazy(() => import('./NativeCheckpointsDialog').then(module => ({ default: module.NativeCheckpointsDialog })));
const Compaction = lazy(() => import('./NativeCompactionDialog').then(module => ({ default: module.NativeCompactionDialog })));
const Turns = lazy(() => import('./NativeTurnInspectorDialog').then(module => ({ default: module.NativeTurnInspectorDialog })));
const Events = lazy(() => import('./NativeEventsDialog').then(module => ({ default: module.NativeEventsDialog })));

/**
 * The dialogs about the chat on screen: searching conversations and bookmarks, and on the built-in
 * agent its file checkpoints, compacting the context and the original event records.
 */
export type ConversationTool = 'search' | 'checkpoints' | 'compaction' | 'turns' | 'records';

const OPEN_EVENT = 'open-conversation-tool';

/** The ⋮ menu asks; {@link ConversationToolsHost} draws the dialog, which outlives the menu. */
export function requestConversationTool(tool: ConversationTool): void {
  window.dispatchEvent(new CustomEvent<ConversationTool>(OPEN_EVENT, { detail: tool }));
}

/**
 * What this chat offers. Search is everyone's; the others belong to the built-in agent, and
 * checkpoints and compaction only while its engine advertises them.
 */
export function useConversationTools(): { native: boolean; rewind: boolean; compaction: boolean } {
  const native = useChatHarness() === 'native';
  const catalog = useCliConfigOrNull();
  const advertised = catalog?.controlResponse?.response.response.capabilities;
  const capabilities = useEngineCapabilities(advertised);
  return {
    native,
    rewind: native && capabilities.rewind && advertised?.rewind === true,
    compaction: native && capabilities.compaction && advertised?.compaction === true,
  };
}

/** Mounted once beside the ⋮ button; draws the dialog that was asked for, one at a time. */
export function ConversationToolsHost() {
  const [open, setOpen] = useState<ConversationTool | null>(null);
  const { native, rewind, compaction } = useConversationTools();
  const close = useCallback(() => setOpen(null), []);

  useEffect(() => {
    const onOpen = (event: Event) => setOpen((event as CustomEvent<ConversationTool>).detail ?? null);
    window.addEventListener(OPEN_EVENT, onOpen);
    return () => window.removeEventListener(OPEN_EVENT, onOpen);
  }, []);

  // A request this chat cannot answer (another agent, a capability the engine took back) opens nothing.
  const allowed = open === 'search'
    || (open === 'checkpoints' && rewind)
    || (open === 'compaction' && compaction)
    || (open === 'turns' && native)
    || (open === 'records' && native);
  // Forgotten rather than kept, so it cannot pop up later when the capability comes back.
  useEffect(() => {
    if (open && !allowed) setOpen(null);
  }, [open, allowed]);
  if (!open || !allowed) return null;
  return (
    <Suspense fallback={null}>
      {open === 'search' && <Panel onClose={close} />}
      {open === 'checkpoints' && <Checkpoints onClose={close} />}
      {open === 'compaction' && <Compaction onClose={close} />}
      {open === 'turns' && <Turns onClose={close} />}
      {open === 'records' && <Events onClose={close} />}
    </Suspense>
  );
}
