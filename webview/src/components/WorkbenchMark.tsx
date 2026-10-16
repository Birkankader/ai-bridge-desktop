import { useId } from 'react';

/** AI Bridge mark: a suspension bridge carrying an AI spark; same drawing as the plugin icon. */
export function WorkbenchMark({ className = '' }: { className?: string }) {
  const gradientId = `ai-bridge-bg-${useId().replace(/:/g, '')}`;
  return (
    <svg viewBox="0 0 40 40" fill="none" aria-hidden="true" className={`workbench-mark ${className}`}>
      <defs>
        <linearGradient id={gradientId} x1="0" y1="0" x2="40" y2="40" gradientUnits="userSpaceOnUse">
          <stop offset="0" stopColor="#6A5CFF" />
          <stop offset="1" stopColor="#14B8A6" />
        </linearGradient>
      </defs>
      <rect width="40" height="40" rx="9" fill={`url(#${gradientId})`} />
      <path d="M8 15.6V27M16.3 15.6V27M23.7 15.6V27M32 15.6V27" stroke="#FFFFFF" strokeWidth="1.2" strokeLinecap="round" opacity="0.7" />
      <path d="M4 21L12.6 9Q20 26 27.4 9L36 21" stroke="#FFFFFF" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
      <rect x="11" y="7.5" width="3.2" height="25" rx="1.6" fill="#FFFFFF" />
      <rect x="25.8" y="7.5" width="3.2" height="25" rx="1.6" fill="#FFFFFF" />
      <path d="M4 27h32" stroke="#FFFFFF" strokeWidth="3" strokeLinecap="round" />
      <path d="M20 6.4l.95 2.75 2.75.95-2.75.95L20 13.8l-.95-2.75-2.75-.95 2.75-.95z" fill="#FFFFFF" />
    </svg>
  );
}
