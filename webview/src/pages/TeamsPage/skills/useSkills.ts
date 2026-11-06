import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeSkillList } from '@/shared';

const messageOf = (caught: unknown) => (caught instanceof Error ? caught.message : String(caught));

/**
 * The skills the core lists (the user's folders, the plugins' and the app's) and their on/off
 * switch. Read again when another window, a paired device or an editor changes them.
 */
export function useSkills() {
  const { send, subscribe, isConnected } = useBridge();
  const [list, setList] = useState<NativeSkillList | null>(null);
  const [error, setError] = useState('');
  const [toggling, setToggling] = useState<string | null>(null);
  const generation = useRef(0);

  const load = useCallback(async () => {
    const mine = ++generation.current;
    try {
      const next = await send<NativeSkillList>(MessageType.GET_NATIVE_SKILLS, {});
      if (mine !== generation.current) return;
      setList(next);
      setError('');
    } catch (caught) {
      if (mine === generation.current) setError(messageOf(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  useEffect(() => subscribe(MessageType.NATIVE_SKILLS_UPDATED, () => { void load(); }), [subscribe, load]);

  /** Takes the list an answer carries. */
  const apply = useCallback((skills: NativeSkillList) => {
    generation.current += 1;
    setList(skills);
  }, []);

  const setEnabled = useCallback(async (name: string, enabled: boolean) => {
    setToggling(name);
    setError('');
    try {
      apply(await send<NativeSkillList>(MessageType.SET_NATIVE_SKILL_ENABLED, { name, enabled }));
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setToggling(null);
    }
  }, [send, apply]);

  return { list, error, setError, toggling, isConnected, send, load, apply, setEnabled };
}

export type Skills = ReturnType<typeof useSkills>;
