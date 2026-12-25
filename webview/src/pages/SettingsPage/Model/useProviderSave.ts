import { useCallback, useRef, useState } from 'react';
import type { SettingSaveState } from '../common/useSavedSetting';
import type { NativeProviderPatch } from './useNativeProvider';
import { useShownProfile } from './useShownProfile';

/**
 * The real promise state of one field of the shown profile: Saving while the IPC call
 * is out, Saved once the latest call resolves, Failed with the latest patch kept
 * for Retry and the core's own reason as `detail`. Only the newest request may
 * change the state, so an older response cannot report Saved over a newer pending
 * save or Failed over a newer success. The patch lives in memory only; a credential
 * is never rendered or persisted, and it is dropped once the latest save succeeds.
 */
export function useProviderSave() {
  const { update } = useShownProfile();
  const [state, setState] = useState<SettingSaveState>('idle');
  const [detail, setDetail] = useState<string | undefined>(undefined);
  const last = useRef<NativeProviderPatch | null>(null);
  const revision = useRef(0);

  const save = useCallback(async (patch: NativeProviderPatch) => {
    const request = revision.current + 1;
    revision.current = request;
    last.current = patch;
    setState('saving');
    setDetail(undefined);
    try {
      await update(patch);
      if (revision.current !== request) return;
      last.current = null;
      setState('saved');
    } catch (error) {
      if (revision.current !== request) return;
      setDetail(error instanceof Error ? error.message : undefined);
      setState('error');
    }
  }, [update]);

  const retry = useCallback(() => {
    if (last.current) void save(last.current);
  }, [save]);

  return { state, detail, save, retry };
}
