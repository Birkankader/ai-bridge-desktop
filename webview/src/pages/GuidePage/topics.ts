import type { ComponentType, SVGProps } from 'react';
import {
  AcademicCapIcon,
  ArrowPathIcon,
  ArrowUturnLeftIcon,
  BoltIcon,
  ChatBubbleLeftRightIcon,
  ClockIcon,
  CommandLineIcon,
  DevicePhoneMobileIcon,
  EnvelopeIcon,
  FlagIcon,
  FolderOpenIcon,
  GlobeAltIcon,
  LightBulbIcon,
  ListBulletIcon,
  MegaphoneIcon,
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
import type { HarnessId } from '@/shared';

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
  /** `settingId`: the setting the page opens at, where the topic is about one; `agent`: whose tab it is on. */
  | { kind: 'settings'; route: Route; settingId?: string; agent?: HarnessId }
  /** The built-in agent's setup dialog; Agents & models when new chats start on another agent. */
  | { kind: 'setup' }
  | { kind: 'teams'; tab: 'teams' | 'agents' | 'skills' }
  | { kind: 'board'; tab?: 'changelog' }
  | { kind: 'scheduled' }
  | { kind: 'mail' }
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
  { id: 'explain', section: 'more', icon: AcademicCapIcon, action: { kind: 'board' } },
  { id: 'changelog', section: 'more', icon: MegaphoneIcon, action: { kind: 'board', tab: 'changelog' } },
  { id: 'mail', section: 'more', icon: EnvelopeIcon, action: { kind: 'mail' } },
  { id: 'web', section: 'more', icon: GlobeAltIcon, action: { kind: 'settings', route: Route.SETTINGS_TOOLS, settingId: 'web-search' } },
  { id: 'mcp', section: 'more', icon: PuzzlePieceIcon, action: { kind: 'settings', route: Route.SETTINGS_TOOLS, settingId: 'mcp-servers' } },
  { id: 'hooks', section: 'more', icon: BoltIcon, action: { kind: 'settings', route: Route.SETTINGS_PLUGINS, settingId: 'hooks' } },
  { id: 'otherDevice', section: 'more', icon: DevicePhoneMobileIcon, action: { kind: 'settings', route: Route.SETTINGS_SYSTEM, settingId: 'remote-access' } },
  { id: 'voiceControl', section: 'more', icon: SpeakerWaveIcon, action: { kind: 'settings', route: Route.SETTINGS_VOICE } },
  {
    id: 'dictation', section: 'more', icon: MicrophoneIcon,
    action: { kind: 'settings', route: Route.SETTINGS_MODEL, settingId: 'native-transcription-model', agent: 'native' },
  },
  { id: 'updates', section: 'more', icon: ArrowPathIcon, action: { kind: 'settings', route: Route.SETTINGS_ABOUT, settingId: 'check-for-updates' } },
];
