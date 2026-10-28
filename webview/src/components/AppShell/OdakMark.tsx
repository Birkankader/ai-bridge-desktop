/**
 * The AI Bridge mark of the Odak boards: a pine tile with one arch of the bridge.
 * Decorative; the name beside it carries the meaning.
 */
export function OdakMark({ className = '' }: { className?: string }) {
  return (
    <svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true" className={`shrink-0 ${className}`}>
      <rect width="18" height="18" rx="5" fill="rgb(var(--accent-primary-rgb))" />
      <path
        d="M4 12.5c1.4-4.2 8.6-4.2 10 0M4 12.5h10"
        stroke="rgb(var(--accent-primary-fg-rgb))"
        strokeWidth="1.6"
        fill="none"
        strokeLinecap="round"
      />
    </svg>
  );
}
