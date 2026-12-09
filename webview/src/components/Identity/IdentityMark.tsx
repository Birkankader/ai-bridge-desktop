import type { IdentityColor, IdentityIcon } from '@/shared';
import { useAgentIdentities, useTeamIdentities } from './identityStore';
import {
  GENERAL_ICON,
  IDENTITY_ICON_COMPONENTS,
  IDENTITY_TILE_CLASS,
  agentLook,
  teamLook,
  type IdentityLook,
} from './identityLook';

export type IdentityMarkSize = 'sm' | 'md' | 'lg';

const BOX: Record<IdentityMarkSize, string> = {
  sm: 'h-[18px] w-[18px] [&>svg]:h-3 [&>svg]:w-3',
  md: 'h-7 w-7 [&>svg]:h-[18px] [&>svg]:w-[18px]',
  lg: 'h-10 w-10 [&>svg]:h-5 [&>svg]:w-5',
};

interface Props {
  look: IdentityLook;
  size?: IdentityMarkSize;
  /**
   * The name, for a mark drawn without it beside: the mark is then an image with that name. Left
   * out, the mark is decoration and is hidden from screen readers, because the name beside it
   * already says who it is.
   */
  label?: string;
  className?: string;
}

/**
 * The face of an agent or a team: its icon on a tile of its colour. Never the only signal: the name
 * is drawn beside it. A team's tile is round and an agent's square, so the two are told apart even
 * in one colour; the general agent has its own neutral mark.
 */
export function IdentityMark({ look, size = 'sm', label, className = '' }: Props) {
  const Icon = look.kind === 'general' ? GENERAL_ICON : IDENTITY_ICON_COMPONENTS[look.icon];
  const tile = IDENTITY_TILE_CLASS[look.kind === 'general' ? 'general' : look.color];
  const shape = look.kind === 'team' ? 'rounded-full' : size === 'sm' ? 'rounded-[5px]' : 'rounded-[7px]';
  const a11y = label ? { role: 'img', 'aria-label': label } : { 'aria-hidden': true as const };
  return (
    <span
      {...a11y}
      data-identity-mark={look.kind}
      data-identity-color={look.kind === 'general' ? undefined : look.color}
      data-identity-icon={look.kind === 'general' ? undefined : look.icon}
      data-identity-size={size}
      className={`inline-grid shrink-0 place-items-center ${shape} ${tile} ${BOX[size]} ${className}`}
    >
      <Icon aria-hidden="true" />
    </span>
  );
}

interface AgentMarkProps {
  /** Null or absent is the general agent. */
  name?: string | null;
  /**
   * The agent's own look when the caller has its list at hand (null for none). Both left out, the
   * window's agent list is read for it.
   */
  color?: IdentityColor | null;
  icon?: IdentityIcon | null;
  size?: IdentityMarkSize;
  label?: string;
  className?: string;
}

/** An agent's mark: what its file names, else the default from its name. */
export function AgentMark({ name, color, icon, size, label, className }: AgentMarkProps) {
  const agents = useAgentIdentities();
  const ownLook = color !== undefined || icon !== undefined;
  const known = !ownLook && name ? agents?.find(agent => agent.name === name) : undefined;
  const look = agentLook(name, ownLook ? color : known?.color, ownLook ? icon : known?.icon);
  return <IdentityMark look={look} size={size} label={label} className={className} />;
}

interface TeamMarkProps {
  id: string;
  /** The team's own look when the caller has it (null or absent for none); else the window's list is read. */
  color?: IdentityColor | null;
  icon?: IdentityIcon | null;
  size?: IdentityMarkSize;
  label?: string;
  className?: string;
}

/** A team's mark: what it names, else the default from its id. */
export function TeamMark({ id, color, icon, size, label, className }: TeamMarkProps) {
  const teams = useTeamIdentities();
  const ownLook = color !== undefined || icon !== undefined;
  const known = ownLook ? undefined : teams?.find(team => team.id === id);
  const look = teamLook(id, ownLook ? color : known?.color, ownLook ? icon : known?.icon);
  return <IdentityMark look={look} size={size} label={label} className={className} />;
}
