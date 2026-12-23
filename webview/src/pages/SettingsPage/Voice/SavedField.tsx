import { useEffect, useState } from 'react';

const FIELD = 'w-full rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm';

interface Props {
  value: string;
  onSave: (value: string) => void;
  ariaLabel: string;
  placeholder?: string;
  /** More than one line. */
  lines?: number;
  maxLength?: number;
}

/** A text that is saved when the user leaves it, or presses Enter in a single line. */
export function SavedField({ value, onSave, ariaLabel, placeholder, lines, maxLength }: Props) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => { if (draft.trim() !== value) onSave(draft.trim()); };
  const shared = { value: draft, 'aria-label': ariaLabel, placeholder, maxLength, className: FIELD, onBlur: commit };
  return lines
    ? <textarea {...shared} rows={lines} onChange={event => setDraft(event.target.value)} />
    : (
      <input {...shared} type="text" onChange={event => setDraft(event.target.value)}
        onKeyDown={event => { if (event.key === 'Enter' && !event.nativeEvent.isComposing) commit(); }} />
    );
}
