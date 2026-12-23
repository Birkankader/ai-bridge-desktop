import type { ComponentType, SVGProps } from 'react';
import {
  ArrowPathIcon,
  ArrowUturnLeftIcon,
  BoltIcon,
  ChatBubbleLeftRightIcon,
  ClockIcon,
  CommandLineIcon,
  DevicePhoneMobileIcon,
  FlagIcon,
  FolderOpenIcon,
  GlobeAltIcon,
  LightBulbIcon,
  ListBulletIcon,
  MicrophoneIcon,
  MagnifyingGlassIcon,
  PaperClipIcon,
  PuzzlePieceIcon,
  QueueListIcon,
  RectangleGroupIcon,
  ShieldCheckIcon,
  SignalIcon,
  SparklesIcon,
  SpeakerWaveIcon,
  UserGroupIcon,
  ViewColumnsIcon,
} from '@heroicons/react/24/outline';
import { Route } from '@/router/routes';

/**
 * The guide's topics: what each is about lives in the `guide` catalog (`topics.<id>.title`,
 * `.body`, `.how`, and `.try` and `.draft` where the topic has an action), and what its button does
 * lives here. A topic is named by the job the user wants done, not by the feature that does it.
 *
 * The first section is a path, read in order; the others are looked up.
 */
export type GuideSectionId = 'start' | 'daily' | 'more';

export const GUIDE_SECTIONS: readonly GuideSectionId[] = ['start', 'daily', 'more'];

/**
 * What a topic's button does. Every one is something the app already does from somewhere else: a
 * page it opens, the palette, or words put into a new chat's composer for the user to send.
 */
export type GuideAction =
  | { kind: 'settings'; route: Route }
  /** The built-in agent's setup dialog; Agents & models when new chats start on another agent. */
  | { kind: 'setup' }
  | { kind: 'teams'; tab: 'teams' | 'agents' | 'skills' }
  | { kind: 'board' }
  | { kind: 'scheduled' }
  | { kind: 'palette' }
  /** `topics.<id>.draft` goes into the composer of a new chat; nothing is sent. */
  | { kind: 'draft' };

export interface GuideTopic {
  id: string;
  section: GuideSectionId;
  icon: ComponentType<SVGProps<SVGSVGElement>>;
  action?: GuideAction;
}

export const GUIDE_TOPICS: readonly GuideTopic[] = [
  { id: 'connect', section: 'start', icon: SignalIcon, action: { kind: 'setup' } },
  { id: 'firstChat', section: 'start', icon: FolderOpenIcon },
  { id: 'composer', section: 'start', icon: PaperClipIcon, action: { kind: 'draft' } },
  { id: 'modes', section: 'start', icon: ShieldCheckIcon, action: { kind: 'settings', route: Route.SETTINGS_PERMISSIONS } },

  { id: 'plan', section: 'daily', icon: ListBulletIcon, action: { kind: 'draft' } },
  { id: 'review', section: 'daily', icon: ArrowUturnLeftIcon },
  { id: 'whileWorking', section: 'daily', icon: QueueListIcon },
  { id: 'panels', section: 'daily', icon: RectangleGroupIcon },
  { id: 'palette', section: 'daily', icon: MagnifyingGlassIcon, action: { kind: 'palette' } },
  { id: 'skills', section: 'daily', icon: CommandLineIcon, action: { kind: 'teams', tab: 'skills' } },
  { id: 'memory', section: 'daily', icon: LightBulbIcon, action: { kind: 'settings', route: Route.SETTINGS_MEMORY } },
  { id: 'longChats', section: 'daily', icon: ChatBubbleLeftRightIcon },

  { id: 'agents', section: 'more', icon: SparklesIcon, action: { kind: 'teams', tab: 'agents' } },
  { id: 'teams', section: 'more', icon: UserGroupIcon, action: { kind: 'teams', tab: 'teams' } },
  { id: 'goal', section: 'more', icon: FlagIcon },
  { id: 'scheduled', section: 'more', icon: ClockIcon, action: { kind: 'scheduled' } },
  { id: 'board', section: 'more', icon: ViewColumnsIcon, action: { kind: 'board' } },
  { id: 'web', section: 'more', icon: GlobeAltIcon, action: { kind: 'settings', route: Route.SETTINGS_TOOLS } },
  { id: 'mcp', section: 'more', icon: PuzzlePieceIcon, action: { kind: 'settings', route: Route.SETTINGS_MCP } },
  { id: 'hooks', section: 'more', icon: BoltIcon, action: { kind: 'settings', route: Route.SETTINGS_PLUGINS } },
  { id: 'otherDevice', section: 'more', icon: DevicePhoneMobileIcon, action: { kind: 'settings', route: Route.SETTINGS_SYSTEM } },
  { id: 'voiceControl', section: 'more', icon: SpeakerWaveIcon, action: { kind: 'settings', route: Route.SETTINGS_VOICE } },
  { id: 'dictation', section: 'more', icon: MicrophoneIcon, action: { kind: 'settings', route: Route.SETTINGS_MODEL } },
  { id: 'updates', section: 'more', icon: ArrowPathIcon, action: { kind: 'settings', route: Route.SETTINGS_ABOUT } },
];
