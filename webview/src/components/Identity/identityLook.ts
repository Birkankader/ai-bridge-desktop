import type { ComponentType, SVGProps } from 'react';
import {
  AcademicCapIcon,
  BeakerIcon,
  BookOpenIcon,
  BugAntIcon,
  CameraIcon,
  ChartBarIcon,
  CircleStackIcon,
  CloudIcon,
  CodeBracketIcon,
  CommandLineIcon,
  CpuChipIcon,
  CubeIcon,
  DocumentTextIcon,
  EyeIcon,
  GlobeAltIcon,
  LightBulbIcon,
  MapIcon,
  PencilIcon,
  PuzzlePieceIcon,
  RocketLaunchIcon,
  ServerIcon,
  ShieldCheckIcon,
  SparklesIcon,
  UserGroupIcon,
  WrenchIcon,
} from '@heroicons/react/24/outline';
import {
  IDENTITY_COLORS,
  IDENTITY_ICONS,
  isIdentityColor,
  isIdentityIcon,
  type IdentityColor,
  type IdentityIcon,
} from '@/shared';

type Icon = ComponentType<SVGProps<SVGSVGElement>>;

/** Each icon id of `shared/identity.ts`, drawn with a Heroicon the app already bundles. */
export const IDENTITY_ICON_COMPONENTS: Record<IdentityIcon, Icon> = {
  map: MapIcon,
  globe: GlobeAltIcon,
  database: CircleStackIcon,
  chart: ChartBarIcon,
  beaker: BeakerIcon,
  bug: BugAntIcon,
  shield: ShieldCheckIcon,
  code: CodeBracketIcon,
  terminal: CommandLineIcon,
  document: DocumentTextIcon,
  book: BookOpenIcon,
  cube: CubeIcon,
  server: ServerIcon,
  cloud: CloudIcon,
  eye: EyeIcon,
  pencil: PencilIcon,
  puzzle: PuzzlePieceIcon,
  rocket: RocketLaunchIcon,
  'light-bulb': LightBulbIcon,
  'academic-cap': AcademicCapIcon,
  camera: CameraIcon,
  wrench: WrenchIcon,
  sparkles: SparklesIcon,
  users: UserGroupIcon,
};

/** The general agent's own icon: none of the ids above, so it is never mistaken for a named agent. */
export const GENERAL_ICON: Icon = CpuChipIcon;

/**
 * The tile and icon colours per name, as whole class strings so Tailwind sees each one. Tokens only
 * (`--identity-<name>-bg` / `-fg` in index.css, one pair per theme).
 */
export const IDENTITY_TILE_CLASS: Record<IdentityColor | 'general', string> = {
  red: 'bg-[var(--identity-red-bg)] text-[var(--identity-red-fg)]',
  orange: 'bg-[var(--identity-orange-bg)] text-[var(--identity-orange-fg)]',
  yellow: 'bg-[var(--identity-yellow-bg)] text-[var(--identity-yellow-fg)]',
  green: 'bg-[var(--identity-green-bg)] text-[var(--identity-green-fg)]',
  cyan: 'bg-[var(--identity-cyan-bg)] text-[var(--identity-cyan-fg)]',
  blue: 'bg-[var(--identity-blue-bg)] text-[var(--identity-blue-fg)]',
  purple: 'bg-[var(--identity-purple-bg)] text-[var(--identity-purple-fg)]',
  pink: 'bg-[var(--identity-pink-bg)] text-[var(--identity-pink-fg)]',
  general: 'bg-[var(--identity-general-bg)] text-[var(--identity-general-fg)]',
};

/** A colour swatch: the strong colour alone, which reads on the card. */
export const IDENTITY_SWATCH_CLASS: Record<IdentityColor, string> = {
  red: 'bg-[var(--identity-red-fg)]',
  orange: 'bg-[var(--identity-orange-fg)]',
  yellow: 'bg-[var(--identity-yellow-fg)]',
  green: 'bg-[var(--identity-green-fg)]',
  cyan: 'bg-[var(--identity-cyan-fg)]',
  blue: 'bg-[var(--identity-blue-fg)]',
  purple: 'bg-[var(--identity-purple-fg)]',
  pink: 'bg-[var(--identity-pink-fg)]',
};

/**
 * The icons a team's default is drawn from: ones that read as a group or an undertaking. An agent's
 * default never uses them, so a team reads differently from an agent at a glance.
 */
export const TEAM_DEFAULT_ICONS: readonly IdentityIcon[] = ['users', 'rocket', 'puzzle', 'light-bulb', 'academic-cap', 'sparkles'];

const AGENT_DEFAULT_ICONS: readonly IdentityIcon[] = IDENTITY_ICONS.filter(icon => !TEAM_DEFAULT_ICONS.includes(icon));

/** What a mark draws: a colour name and an icon id, or the general agent's fixed neutral pair. */
export type IdentityLook =
  | { kind: 'agent' | 'team'; color: IdentityColor; icon: IdentityIcon }
  | { kind: 'general' };

/**
 * FNV-1a over the string's UTF-16 code units: the same string always gives the same number, in any
 * window and after any restart, so a default never changes on its own.
 */
export function stableHash(text: string): number {
  let hash = 0x811c9dc5;
  for (let index = 0; index < text.length; index += 1) {
    hash ^= text.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

function defaultLook(key: string, icons: readonly IdentityIcon[]): { color: IdentityColor; icon: IdentityIcon } {
  const hash = stableHash(key);
  return {
    color: IDENTITY_COLORS[hash % IDENTITY_COLORS.length],
    icon: icons[Math.floor(hash / IDENTITY_COLORS.length) % icons.length],
  };
}

/** The default an agent gets when its file names no look: from its name (agents have no id). */
export function defaultAgentLook(name: string) {
  return defaultLook(name, AGENT_DEFAULT_ICONS);
}

/** The default a team gets: from its id, so renaming a team does not change its look. */
export function defaultTeamLook(id: string) {
  return defaultLook(id, TEAM_DEFAULT_ICONS);
}

/**
 * An agent's look: what its file names, each part on its own, else the default from its name. A
 * value the app does not know is ignored, never an error. No name is the general agent.
 */
export function agentLook(name: string | null | undefined, color?: unknown, icon?: unknown): IdentityLook {
  if (!name) return { kind: 'general' };
  const fallback = defaultAgentLook(name);
  return {
    kind: 'agent',
    color: isIdentityColor(color) ? color : fallback.color,
    icon: isIdentityIcon(icon) ? icon : fallback.icon,
  };
}

/** A team's look: what it names, else the default from its id. */
export function teamLook(id: string, color?: unknown, icon?: unknown): IdentityLook {
  const fallback = defaultTeamLook(id);
  return {
    kind: 'team',
    color: isIdentityColor(color) ? color : fallback.color,
    icon: isIdentityIcon(icon) ? icon : fallback.icon,
  };
}
