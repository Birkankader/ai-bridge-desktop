import { useLayoutEffect, useMemo, useRef } from 'react';
import { terminalText } from '@/hooks/chatStream/liveOutput';

/**
 * Command output, cleaned of terminal escapes and always left to right. It follows new output while
 * the reader is at the end, and stays put once they have scrolled up to read.
 */
export function NativeOutputPane({ text, label }: { text: string; label?: string }) {
  const pane = useRef<HTMLPreElement>(null);
  const pinned = useRef(true);
  const shown = useMemo(() => terminalText(text), [text]);

  useLayoutEffect(() => {
    const element = pane.current;
    if (element && pinned.current) element.scrollTop = element.scrollHeight;
  }, [shown]);

  return (
    <div>
      {label && <p className="m-0 mb-0.5 text-[0.9615rem] text-text-tertiary">{label}</p>}
      <pre
        ref={pane}
        dir="ltr"
        data-native-output
        onScroll={(event) => {
          const element = event.currentTarget;
          pinned.current = element.scrollHeight - element.scrollTop - element.clientHeight < 16;
        }}
        className="m-0 max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-base p-2 font-mono"
      >
        {shown}
      </pre>
    </div>
  );
}
