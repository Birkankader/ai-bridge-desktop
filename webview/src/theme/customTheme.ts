import { DEFAULT_SETTINGS, SettingKey, ThemeMode, type SettingsState } from '@/types/settings';
import { isMessageColor, messageColorChannels } from '@/utils/messageColors';

export type Palette = SettingsState[SettingKey.CUSTOM_THEME];

export function readPalette(value?: Partial<Palette> | null): Palette {
  return isMessageColor(value?.background) && isMessageColor(value?.accent)
    ? { background: value.background, accent: value.accent }
    : DEFAULT_SETTINGS.customTheme;
}

function channels(hex: string): number[] {
  return messageColorChannels(hex).split(' ').map(Number);
}

/** Choose the higher-contrast of black and white under WCAG relative luminance. */
function darkSurface(color: string): boolean {
  const [r, g, b] = channels(color).map(n => {
    const s = n / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.179;
}

export function themeBase(theme: ThemeMode, palette?: Palette): ThemeMode {
  if (theme === ThemeMode.CUSTOM) return darkSurface(readPalette(palette).background) ? ThemeMode.DARK : ThemeMode.LIGHT;
  // Every live scene has a dark palette.
  return theme === ThemeMode.MODERN_TECHNICAL || theme === ThemeMode.SCENE ? ThemeMode.DARK : theme;
}

function mix(hex: string, target: number, amount: number): string {
  return channels(hex).map(n => Math.round(n + (target - n) * amount)).join(' ');
}

export function paletteTokens({ background, accent }: Palette): Record<string, string> {
  const ink = darkSurface(background) ? 255 : 0;
  const onAccent = darkSurface(accent) ? 255 : 0;
  return {
    '--surface-base-rgb': messageColorChannels(background),
    '--surface-sunken-rgb': mix(background, 0, 0.15),
    '--surface-raised-rgb': mix(background, ink, 0.04),
    '--surface-overlay-rgb': mix(background, ink, 0.07),
    '--surface-hover-rgb': mix(background, ink, 0.10),
    '--surface-pressed-rgb': mix(background, ink, 0.15),
    '--text-primary-rgb': mix(background, ink, 1),
    '--text-secondary-rgb': mix(background, ink, 0.83),
    '--text-tertiary-rgb': mix(background, ink, 0.72),
    '--border-default-rgb': mix(background, ink, 0.18),
    '--border-subtle-rgb': mix(background, ink, 0.10),
    '--border-strong-rgb': mix(background, ink, 0.30),
    '--border-divider-rgb': mix(background, ink, 0.13),
    '--border-focus-rgb': messageColorChannels(accent),
    '--accent-primary-rgb': messageColorChannels(accent),
    '--accent-primary-hover-rgb': mix(accent, 255 - onAccent, 0.12),
    '--accent-primary-pressed-rgb': mix(accent, 255 - onAccent, 0.20),
    '--accent-primary-fg-rgb': [onAccent, onAccent, onAccent].join(' '),
    '--accent-primary-subtle': `rgb(${messageColorChannels(accent)} / 16%)`,
  };
}
