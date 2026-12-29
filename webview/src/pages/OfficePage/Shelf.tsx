import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { CheckCircleIcon, CubeIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import type { ShopOutcome } from './useOffice';
import { drawThumbnails, keptThumbnail } from './room/thumbnails';

/** What the shop and the user's own things share: the pictures, a tile, a shelf of them, and what a question to the office server came to. */

/** The picture of each of `ids`, as it is drawn. */
export function usePictures(ids: readonly string[], night: boolean): Record<string, string> {
  const key = [...new Set(ids)].join(' ');
  const list = useMemo(() => key.split(' ').filter(Boolean), [key]);
  const [pictures, setPictures] = useState<Record<string, string>>({});
  useEffect(() => {
    const first: Record<string, string> = {};
    for (const id of list) {
      const url = keptThumbnail(id, night);
      if (url) first[id] = url;
    }
    setPictures(first);
    const abort = new AbortController();
    void drawThumbnails(list, night, (id, url) => {
      setPictures(previous => ({ ...previous, [id]: url }));
    }, abort.signal).catch(() => undefined);
    return () => abort.abort();
  }, [list, night]);
  return pictures;
}

export interface Told {
  tone: 'ok' | 'error';
  text: string;
}

/** Asks the office server for something and keeps what came of it, to be said by {@link Said}. */
export function useAsk(): {
  busy: boolean;
  told: Told | null;
  ask: (run: () => Promise<ShopOutcome>, done: (outcome: ShopOutcome) => string | null) => Promise<void>;
} {
  const { t } = useTranslation('office');
  const [busy, setBusy] = useState(false);
  const [told, setTold] = useState<Told | null>(null);
  const ask = async (run: () => Promise<ShopOutcome>, done: (outcome: ShopOutcome) => string | null) => {
    setBusy(true);
    setTold(null);
    try {
      const outcome = await run();
      if (outcome.refused) {
        setTold({ tone: 'error', text: t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }) });
      } else {
        const text = done(outcome);
        if (text) setTold({ tone: 'ok', text });
      }
    } catch (error) {
      setTold({ tone: 'error', text: error instanceof Error ? error.message : String(error) });
    } finally {
      setBusy(false);
    }
  };
  return { busy, told, ask };
}

export function Said({ told }: { told: Told | null }) {
  if (!told) return null;
  return (
    <p
      role={told.tone === 'error' ? 'alert' : 'status'}
      className={`m-0 flex items-start gap-1.5 text-xs ${told.tone === 'error' ? 'text-state-error-fg' : 'text-text-secondary'}`}
    >
      {told.tone === 'ok' && <CheckCircleIcon className="mt-px h-4 w-4 shrink-0 text-[#3fb468]" aria-hidden="true" />}
      {told.text}
    </p>
  );
}

/** The bar of a panel that stays at its top while the shelves under it scroll. */
export function ShelfBar({ children }: { children: ReactNode }) {
  return (
    <div className="sticky -top-4 z-10 -mx-4 flex items-center gap-2 border-b border-border-subtle bg-surface-sunken/95 px-4 py-2 backdrop-blur-sm">
      {children}
    </div>
  );
}

/** A shelf: its name, how many are on it, and what stands on it. */
export function Shelf({ id, title, count, children }: { id: string; title: string; count?: number; children: ReactNode }) {
  return (
    <section aria-labelledby={id} className="space-y-1.5">
      <h3 id={id} className="m-0 flex items-baseline gap-1.5 text-xs font-semibold text-text-primary">
        {title}{count !== undefined && <span className="text-2xs font-normal tabular-nums text-text-tertiary">{count}</span>}
      </h3>
      {children}
    </section>
  );
}

/** The picture of a thing, or a plain cube where none can be drawn. */
export function Picture({ url, className = 'h-7 w-7' }: { url: string | undefined; className?: string }) {
  return url
    ? <img src={url} alt="" className="h-full w-full object-contain" draggable={false} />
    : <CubeIcon className={`${className} text-text-tertiary/60`} aria-hidden="true" />;
}

/** One thing on a shelf: its picture with what is said over it, its name and a line under it. */
export function Tile({ picture, name, line, over, chosen, on, dim, disabled, title, onClick }: {
  picture: string | undefined;
  name: string;
  line?: ReactNode;
  over?: ReactNode;
  /** Whether it is chosen; undefined for a tile that only does something. */
  chosen?: boolean;
  /** Whether the user has it on: worn, or on the desk. */
  on?: boolean;
  dim?: boolean;
  disabled?: boolean;
  title?: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-pressed={chosen}
      disabled={disabled}
      title={title}
      onClick={onClick}
      className={`flex w-full flex-col overflow-hidden rounded-[10px] border bg-surface-overlay text-start transition-colors disabled:cursor-not-allowed ${chosen
        ? 'border-accent-primary ring-1 ring-accent-primary'
        : on ? 'border-[#3fb468]/70 hover:border-[#3fb468]' : 'border-border-subtle hover:border-border-default disabled:hover:border-border-subtle'}`}
    >
      <span className={`relative flex aspect-[4/3] w-full items-center justify-center bg-surface-sunken ${dim ? 'opacity-60' : ''}`}>
        <Picture url={picture} />
        {over}
      </span>
      <span className="flex w-full flex-col gap-0.5 px-2 py-1.5">
        <span className="line-clamp-2 min-h-[2lh] text-xs font-medium leading-snug text-text-primary">{name}</span>
        {line !== undefined && <span className="text-2xs tabular-nums text-text-secondary">{line}</span>}
      </span>
    </button>
  );
}

/** The mark over the picture of a thing the user has: in green while it is worn or on the desk. */
export function HaveBadge({ on, children }: { on: boolean; children: ReactNode }) {
  return (
    <span className={`absolute end-1 top-1 rounded-full px-1.5 py-px text-2xs font-semibold ${on ? 'bg-[#2f9a57] text-white' : 'bg-surface-overlay/90 text-text-secondary'}`}>
      {children}
    </span>
  );
}
