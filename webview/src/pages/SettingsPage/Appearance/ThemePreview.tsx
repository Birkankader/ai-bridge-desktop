import { ThemeMode } from '@/types/settings';
import { paletteTokens, type Palette } from '@/theme/customTheme';

const LIGHT = ['#f5f7f9', '#ffffff', '#1b2430', '#1f6b57'];
const DARK = ['#161b21', '#1e242c', '#e8ecf1', '#46b99a'];
const TECHNICAL = ['#111416', '#1a1c1f', '#e2e2e6', '#d97757'];

function MiniChat({ colors, className }: { colors: string[]; className?: string }) {
  const [base, raised, ink, accent] = colors;
  return (
    <svg viewBox="0 0 144 72" preserveAspectRatio="none" aria-hidden="true"
      className={`absolute inset-0 h-full w-full ${className ?? ''}`}>
      <rect width="144" height="72" fill={base} />
      <rect width="34" height="72" fill={raised} />
      <circle cx="9" cy="10" r="3" fill={accent} />
      <path d="M16 10h10M7 24h19M7 31h14M7 38h17" stroke={ink} strokeWidth="2.5" opacity=".45" />
      <rect x="43" y="10" width="42" height="4" rx="2" fill={ink} opacity=".8" />
      <rect x="90" y="21" width="44" height="10" rx="5" fill={accent} opacity=".25" />
      <circle cx="47" cy="37" r="3" fill={accent} />
      <path d="M55 37h55M55 43h35" stroke={ink} strokeWidth="2.5" opacity=".5" />
      <rect x="43" y="54" width="91" height="12" rx="5" fill={raised} stroke={ink} strokeOpacity=".15" />
      <circle cx="127" cy="60" r="3.5" fill={accent} />
    </svg>
  );
}

export function ThemePreview({ mode, palette }: { mode: ThemeMode; palette: Palette }) {
  let colors = LIGHT;
  if (mode === ThemeMode.DARK) colors = DARK;
  if (mode === ThemeMode.MODERN_TECHNICAL) colors = TECHNICAL;
  if (mode === ThemeMode.CUSTOM) {
    const tokens = paletteTokens(palette);
    colors = [palette.background, `rgb(${tokens['--surface-raised-rgb']})`, `rgb(${tokens['--text-primary-rgb']})`, palette.accent];
  }
  return (
    <span aria-hidden="true" className="relative block aspect-[2/1] w-full overflow-hidden border-b border-border-default">
      <MiniChat colors={colors} />
      {mode === ThemeMode.SYSTEM && <MiniChat colors={DARK} className="[clip-path:polygon(60%_0,100%_0,100%_100%,40%_100%)]" />}
    </span>
  );
}
