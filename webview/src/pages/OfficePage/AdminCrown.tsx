import { CROWN_PATH } from './adminMark';

/**
 * The crown that marks what is an office admin's: beside their name, and on the things only they can
 * have. With a `label` it says so to a screen reader and on hover; without one it is decoration
 * beside words that already do.
 */
export function AdminCrown({ label, className = 'h-3.5 w-3.5 shrink-0 text-[#d99a1c]' }: { label?: string; className?: string }) {
  if (!label) {
    return (
      <svg viewBox="0 0 16 16" className={className} aria-hidden="true">
        <path d={CROWN_PATH} fill="currentColor" />
      </svg>
    );
  }
  return (
    <span className="inline-flex shrink-0" title={label}>
      <svg viewBox="0 0 16 16" className={className} role="img" aria-label={label}>
        <path d={CROWN_PATH} fill="currentColor" />
      </svg>
    </span>
  );
}
