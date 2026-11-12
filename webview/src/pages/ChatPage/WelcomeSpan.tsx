import { useId } from 'react';

/** The hangers of the span: where each meets the arc, for the arc `M20 140 Q320 -112 620 140`. */
const HANGERS = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9].map(t => ({
  x: 20 + 600 * t,
  y: 140 - 504 * t * (1 - t),
}));

/**
 * The picture over the welcome screen: one span of a bridge, drawn in light once when the screen
 * arrives (styles/atmosphere.css). The arc takes the brand gradient, the deck and the hangers are
 * hairlines of the text colour, and the arc's reflection fades into the page below the deck.
 * Decoration only: hidden from assistive technology, and left out on a short window.
 */
export function WelcomeSpan() {
  const id = useId().replace(/:/g, '');
  const light = `span-light-${id}`;
  const fade = `span-fade-${id}`;
  return (
    <>
      <div aria-hidden="true" className="workbench-span-glow" />
      <svg aria-hidden="true" focusable="false" viewBox="0 0 640 200" className="workbench-span">
        <defs>
          <linearGradient id={light} x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" style={{ stopColor: 'var(--brand-from)', stopOpacity: 0 }} />
            <stop offset="0.18" style={{ stopColor: 'var(--brand-from)' }} />
            <stop offset="0.82" style={{ stopColor: 'var(--brand-to)' }} />
            <stop offset="1" style={{ stopColor: 'var(--brand-to)', stopOpacity: 0 }} />
          </linearGradient>
          <linearGradient id={fade} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#fff" stopOpacity="0.5" />
            <stop offset="1" stopColor="#fff" stopOpacity="0" />
          </linearGradient>
          <mask id={`${fade}-mask`} maskUnits="userSpaceOnUse" x="0" y="140" width="640" height="60">
            <rect x="0" y="140" width="640" height="60" fill={`url(#${fade})`} />
          </mask>
        </defs>
        {HANGERS.map(({ x, y }) => (
          <path key={x} className="span-cable" d={`M${x} ${y.toFixed(1)}V140`} />
        ))}
        <path className="span-deck" d="M0 140H640" />
        <path className="span-arc" pathLength={1} stroke={`url(#${light})`} d="M20 140Q320 -112 620 140" />
        <path className="span-reflection" pathLength={1} stroke={`url(#${light})`} mask={`url(#${fade}-mask)`} d="M20 140Q320 392 620 140" />
      </svg>
    </>
  );
}
