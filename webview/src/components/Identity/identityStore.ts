import { useSyncExternalStore } from 'react';
import { getBridge } from '@/api/bridge/Bridge';
import {
  MessageType,
  type NativeAgent,
  type NativeAgentList,
  type NativeTeamTemplate,
  type NativeTeamTemplateList,
} from '@/shared';

/**
 * One list the core keeps, read once per window and read again when the core says it changed. Every
 * mark in the window reads the same copy, so a board of twenty cards asks the core once. Nothing
 * is read until a component asks for it, and nothing while the window has no connection.
 */
function createListStore<T>(request: MessageType, push: MessageType, pick: (answer: unknown) => T[]) {
  let items: T[] | null = null;
  let listeners = new Set<() => void>();
  let started = false;
  let generation = 0;
  let stop: Array<() => void> = [];

  const emit = () => listeners.forEach(listener => listener());

  const load = () => {
    const bridge = getBridge();
    if (!bridge.isConnected) return;
    const mine = ++generation;
    bridge.request<unknown>(request, {})
      .then(answer => {
        if (mine !== generation) return;
        items = pick(answer);
        emit();
      })
      .catch(() => {
        // A mark is decoration: without the list it draws the default, which names nothing wrong.
      });
  };

  const start = () => {
    if (started) return;
    started = true;
    const bridge = getBridge();
    stop = [
      bridge.subscribe(push, load),
      bridge.onConnectionChange(connected => { if (connected) load(); }),
    ];
    load();
  };

  return {
    subscribe(listener: () => void) {
      listeners.add(listener);
      start();
      return () => { listeners.delete(listener); };
    },
    snapshot: () => items,
    /** For tests: forget the list and the subscription, as a new window would. */
    reset() {
      stop.forEach(off => off());
      stop = [];
      items = null;
      listeners = new Set();
      started = false;
      generation += 1;
    },
  };
}

const agentStore = createListStore<NativeAgent>(
  MessageType.GET_NATIVE_AGENTS,
  MessageType.NATIVE_AGENTS_UPDATED,
  answer => (answer as NativeAgentList)?.agents ?? [],
);

const teamStore = createListStore<NativeTeamTemplate>(
  MessageType.GET_NATIVE_TEAM_TEMPLATES,
  MessageType.NATIVE_TEAM_TEMPLATES_UPDATED,
  answer => (answer as NativeTeamTemplateList)?.templates ?? [],
);

/**
 * The agents of this window (`GET_NATIVE_AGENTS`), read once and again on `NATIVE_AGENTS_UPDATED`,
 * for the marks drawn where no agent list is at hand: null until it has arrived.
 */
export function useAgentIdentities(): NativeAgent[] | null {
  return useSyncExternalStore(agentStore.subscribe, agentStore.snapshot, agentStore.snapshot);
}

/** The team templates of this window, the same way, on `NATIVE_TEAM_TEMPLATES_UPDATED`. */
export function useTeamIdentities(): NativeTeamTemplate[] | null {
  return useSyncExternalStore(teamStore.subscribe, teamStore.snapshot, teamStore.snapshot);
}

/** For tests: start both lists over. */
export function resetIdentityStores(): void {
  agentStore.reset();
  teamStore.reset();
}
