import { useEffect, useRef, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { CONNECTION_ENV_KEYS, type ConnectionEnv, type ConnectionEnvKey, type ConnectionTestResult } from '@/shared/connection-settings';
import { MessageType } from '@/shared';

const EMPTY: ConnectionEnv = { ANTHROPIC_AUTH_TOKEN: '', ANTHROPIC_BASE_URL: '', ANTHROPIC_MODEL: '' };
type SaveState = 'idle' | 'saving' | 'saved' | 'error';

export function useUserEnvironment() {
  const { send } = useBridge();
  const [values, setValues] = useState<ConnectionEnv>(EMPTY);
  const [loading, setLoading] = useState(true);
  const [supported, setSupported] = useState(false);
  const [loadError, setLoadError] = useState(false);
  const [saveState, setSaveState] = useState<SaveState>('idle');
  const [testing, setTesting] = useState(false);
  const [result, setResult] = useState<ConnectionTestResult | null>(null);
  const saved = useRef<ConnectionEnv>(EMPTY);
  const queue = useRef<Promise<void>>(Promise.resolve());
  const revision = useRef(0);
  const pending = useRef(0);
  const failedKeys = useRef(new Set<ConnectionEnvKey>());

  useEffect(() => {
    let active = true;
    void send<{ status: string; supported?: boolean; values?: ConnectionEnv }>(MessageType.GET_WINDOWS_USER_ENV).then(response => {
      if (!active) return;
      if (response.status !== 'ok') throw new Error();
      setSupported(response.supported === true);
      if (response.values) { setValues(response.values); saved.current = response.values; }
    }).catch(() => { if (active) setLoadError(true); })
      .finally(() => { if (active) setLoading(false); });
    // revision is a counter, not a DOM node: the cleanup must bump its latest value.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- see above
    return () => { active = false; revision.current++; };
  }, [send]);

  const change = (key: ConnectionEnvKey, value: string) => {
    revision.current++;
    setValues(current => ({ ...current, [key]: value }));
    setResult(null);
    setSaveState(failedKeys.current.size > 0 ? 'error' : 'idle');
  };

  const save = (key: ConnectionEnvKey) => {
    if (!supported) return;
    const value = values[key];
    if (value === saved.current[key] && !failedKeys.current.has(key) && pending.current === 0) return;
    pending.current++;
    setSaveState('saving');
    // Serialize blur saves: rapid tabbing cannot let an older write finish last.
    queue.current = queue.current.then(async () => {
      if (value === saved.current[key] && !failedKeys.current.has(key)) return;
      const response = await send<{ status: string }>(MessageType.SAVE_WINDOWS_USER_ENV, { key, value });
      if (response.status !== 'ok') throw new Error();
      saved.current = { ...saved.current, [key]: value };
      failedKeys.current.delete(key);
    }).catch(() => { failedKeys.current.add(key); }).finally(() => {
      pending.current--;
      setSaveState(failedKeys.current.size > 0 ? 'error' : pending.current > 0 ? 'saving' : 'saved');
    });
  };

  const test = async () => {
    if (testing) return;
    const currentRevision = revision.current;
    setTesting(true);
    setResult(null);
    try {
      const response = await send<ConnectionTestResult & { status: string }>(MessageType.TEST_CONNECTION, { values }, { timeout: 20_000 });
      if (currentRevision === revision.current) setResult(response.status === 'ok' ? response : { code: 'unreachable' });
    } catch { if (currentRevision === revision.current) setResult({ code: 'unreachable' }); }
    finally { setTesting(false); }
  };
  return { values, loading, supported, loadError, saveState, testing, result, change, save, test, keys: CONNECTION_ENV_KEYS };
}
