import { IconType } from '@/types/commandPalette';
import { i18n } from '@/i18n';
import { StaticItem } from '../../types';
import { enKeyword } from '../../enKeyword';
import { clearConversation } from '../../clearConversation';
import { createToggleSidebarItem } from './ToggleSidebarItem';
import { MentionShortcutHint } from './MentionShortcutHint';

/**
 * Fired when the user runs `/resume`. The session dropdown opens (browse/resume
 * past conversations) and the composer clears the `/resume` text. Issue #28.
 */
export const OPEN_SESSION_DROPDOWN_EVENT = 'command-palette:open-session-dropdown';

/**
 * Fired when the user picks "Schedule a message" from the Context section. The
 * ChatInput opens the schedule-send popover (pre-filled from the composer
 * draft).
 */
export const OPEN_SCHEDULE_SEND_EVENT = 'command-palette:open-schedule-send';

/**
 * Built on demand (not a module-eval constant) so the labels resolve against
 * the current locale after i18n init. Called once when the registry registers
 * the Context section.
 */
export const getContextItems = (): StaticItem[] => [
  new StaticItem('attach-file', i18n.t('commandPalette:context.attachFile'), {
    keywords: [enKeyword('commandPalette:context.attachFile')],
    icon: IconType.File,
    disabled: false,
    action: async () => {
      window.dispatchEvent(new CustomEvent('command-palette:attach-files'));
    },
  }),
  new StaticItem('mention-file', i18n.t('commandPalette:context.mentionFile'), {
    keywords: [enKeyword('commandPalette:context.mentionFile')],
    icon: IconType.File,
    disabled: false,
    // Ctrl/Cmd+P does the same thing from anywhere in the chat.
    valueComponent: MentionShortcutHint,
    action: async () => {
      window.dispatchEvent(new CustomEvent('command-palette:mention-file'));
    },
  }),
  new StaticItem('clear-conversation', i18n.t('commandPalette:context.clearConversation'), {
    keywords: [enKeyword('commandPalette:context.clearConversation'), 'clear'],
    disabled: false,
    // The same as /clear and its shortcut: a chat that is still working asks first.
    serviceAction: clearConversation,
  }),
  // Search-only: surfaces when the user types `/resume`. Brings up the session
  // rail with the keyboard in its search, so past conversations can be found and resumed (issue #28).
  new StaticItem('resume-conversation', i18n.t('commandPalette:context.resumeConversation'), {
    keywords: [enKeyword('commandPalette:context.resumeConversation'), 'resume'],
    disabled: false,
    searchOnly: true,
    action: async () => {
      window.dispatchEvent(new CustomEvent(OPEN_SESSION_DROPDOWN_EVENT));
    },
  }),
  createToggleSidebarItem(),
  // Search-only: surfaces when the user types `/workflows` (mirrors the CLI's
  // /workflows). Opens the Background tasks panel — a local action, no message
  // is sent to Claude. A built-in chat has subtasks in its place, and the provider names the row so.
  new StaticItem('open-workflows', i18n.t('shell:rail.backgroundTasks'), {
    disabled: false,
    searchOnly: true,
    keywords: [enKeyword('shell:rail.backgroundTasks'), 'workflows'],
    serviceAction: async (services) => {
      services.workflowState.openPanel();
    },
  }),
  // Bottom of the Context section: opens the "schedule send" popover, pre-filled
  // from the composer draft.
  new StaticItem('schedule-send', i18n.t('commandPalette:context.scheduleSend'), {
    keywords: [enKeyword('commandPalette:context.scheduleSend'), 'schedule', 'send later', 'remind', 'planla', 'hatırlat'],
    icon: IconType.Clock,
    disabled: false,
    action: async () => {
      window.dispatchEvent(new CustomEvent(OPEN_SCHEDULE_SEND_EVENT));
    },
  }),
];
