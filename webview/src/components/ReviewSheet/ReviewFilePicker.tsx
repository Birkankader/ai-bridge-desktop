import { useEffect, useId, useRef, useState } from 'react';
import { ChevronDownIcon, DocumentDuplicateIcon } from '@heroicons/react/24/outline';
import { fuzzyScore } from '@/components/AppShell/palette/fuzzy';
import { useTranslation } from '@/i18n';
import type { SheetContextValue } from './SheetParts';

export function ReviewFilePicker({ files, selected, onSelect, registerEscape }: {
  files: readonly { path: string; detail: string }[];
  selected: string;
  onSelect(path: string): void;
  registerEscape?: SheetContextValue['registerEscape'];
}) {
  const { t } = useTranslation('review');
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const container = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const matches = open ? files.filter(file => fuzzyScore(query, file.path) !== null) : [];

  useEffect(() => {
    if (!open) return;
    input.current?.focus();
    const unregister = registerEscape?.(() => {
      setOpen(false);
      trigger.current?.focus();
      return true;
    });
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !container.current?.contains(event.target)) setOpen(false);
    };
    document.addEventListener('pointerdown', outside);
    return () => { unregister?.(); document.removeEventListener('pointerdown', outside); };
  }, [open, registerEscape]);

  return <div ref={container} className="review-tree-picker" onBlur={event => {
    if (event.relatedTarget instanceof Node && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
  }}>
    <button ref={trigger} type="button" aria-expanded={open} aria-controls={open ? id : undefined}
      aria-label={t('tree.files')} onClick={() => { setQuery(''); setOpen(!open); }}>
      <DocumentDuplicateIcon aria-hidden /> {t('tree.files')} · {files.length} <ChevronDownIcon aria-hidden />
    </button>
    {open && <div id={id} className="review-file-menu">
      <input ref={input} type="search" value={query} onChange={event => setQuery(event.target.value)}
        aria-label={t('tree.findFile')} placeholder={t('tree.findFile')} />
      <ul aria-label={t('tree.files')}>
        {matches.map(file => <li key={file.path}>
          <button type="button" aria-current={file.path === selected ? 'true' : undefined}
            onClick={() => { onSelect(file.path); setOpen(false); trigger.current?.focus(); }}>
            <bdi dir="ltr">{file.path}</bdi>
            <span className="ms-auto shrink-0 text-text-secondary">{file.detail}</span>
          </button>
        </li>)}
      </ul>
      {matches.length === 0 && <p role="status">{t('tree.noMatch')}</p>}
    </div>}
  </div>;
}
