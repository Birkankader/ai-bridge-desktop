import { useCallback, useEffect, useLayoutEffect, useRef, type TextareaHTMLAttributes } from 'react';

type Props = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, 'rows' | 'value'> & {
  value: string;
  /** The height when empty or short, in rows. */
  minRows?: number;
  /** Past this many pixels the box scrolls instead of growing. */
  maxHeight?: number;
};

/**
 * A textarea as tall as its text: a comment is read whole without dragging the corner. It fits
 * again when the text changes and when its width does, since a narrower box wraps into more lines.
 */
export function GrowingTextarea({ minRows = 2, maxHeight = 480, value, style, ...props }: Props) {
  const ref = useRef<HTMLTextAreaElement>(null);

  const fit = useCallback(() => {
    const box = ref.current;
    if (!box) return;
    box.style.height = 'auto';
    // scrollHeight leaves out the borders, which a border-box height includes.
    const borders = box.offsetHeight - box.clientHeight;
    const wanted = box.scrollHeight + borders;
    box.style.height = `${Math.min(wanted, maxHeight)}px`;
    box.style.overflowY = wanted > maxHeight ? 'auto' : 'hidden';
  }, [maxHeight]);

  useLayoutEffect(fit, [value, fit]);

  useEffect(() => {
    const box = ref.current;
    if (!box || typeof ResizeObserver === 'undefined') return;
    let width = box.clientWidth;
    const observer = new ResizeObserver(() => {
      if (box.clientWidth === width) return;
      width = box.clientWidth;
      fit();
    });
    observer.observe(box);
    return () => observer.disconnect();
  }, [fit]);

  return <textarea ref={ref} rows={minRows} value={value} style={{ resize: 'none', ...style }} {...props} />;
}
