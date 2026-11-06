import type { ConfirmOptions } from '@/components/ConfirmDialog/useConfirmDialog';
import type { NativeSkillDetail } from '@/shared';

type Translate = (key: string, options?: Record<string, unknown>) => string;

/**
 * A name or a path inside a sentence, set apart so a right-to-left sentence keeps its `/` and
 * dots in place (first-strong isolate ... pop).
 */
const isolate = (text: string): string => `\u2068${text}\u2069`;

/** Past this many, the question names the first ones and counts the rest. */
const LISTED_FILES = 12;

/** The files a delete takes with it: `SKILL.md` and its own files, one per line. */
function fileLines(t: Translate, detail: NativeSkillDetail): string {
  const paths = ['SKILL.md', ...detail.files.map(file => file.path)];
  const shown = paths.slice(0, LISTED_FILES);
  const more = paths.length - shown.length;
  return [...shown.map(path => `• ${isolate(path)}`), ...(more > 0 ? [t('skills.delete.more', { count: more })] : [])].join('\n');
}

/**
 * Deleting a skill of the user's: its whole folder, every file named. For a copy of the app's or a
 * plugin's skill it says that one is used again: for the app's, the question is "Restore the
 * app's version".
 */
export function skillDeleteQuestion(t: Translate, detail: NativeSkillDetail): ConfirmOptions {
  const restoresApp = detail.replaces?.source === 'app';
  const first = detail.replaces === null
    ? t('skills.delete.message')
    : detail.replaces.source === 'app'
      ? t('skills.restore.message')
      : t('skills.delete.restoresPlugin', { plugin: detail.replaces.plugin });
  return {
    title: restoresApp ? t('skills.restore.title', { name: detail.name }) : t('skills.delete.title', { name: detail.name }),
    message: `${first}\n\n${fileLines(t, detail)}`,
    confirmLabel: restoresApp ? t('skills.restore.confirm') : t('skills.delete.confirm'),
    variant: 'danger',
  };
}

/** Renaming a skill: its folder moves, and its `/` command takes the new name. */
export function skillRenameQuestion(t: Translate, from: string, to: string): ConfirmOptions {
  return {
    title: t('skills.rename.title', { from, to }),
    message: t('skills.rename.message', { from, to }),
    confirmLabel: t('skills.rename.confirm'),
  };
}

/** Leaving the skill editor with unsaved changes (the form, or an open file of the skill). */
export function skillLeaveQuestion(t: Translate): ConfirmOptions {
  return {
    title: t('skills.leave.title'),
    message: t('skills.leave.message'),
    confirmLabel: t('skills.leave.confirm'),
    cancelLabel: t('skills.leave.stay'),
    variant: 'danger',
  };
}

/** Deleting one of a skill's own files. */
export function skillFileDeleteQuestion(t: Translate, path: string): ConfirmOptions {
  return {
    title: t('skills.ownFiles.delete.title', { path: isolate(path) }),
    message: t('skills.ownFiles.delete.message'),
    confirmLabel: t('skills.ownFiles.delete.confirm'),
    variant: 'danger',
  };
}

/** Closing a skill's file with unsaved text. */
export function skillFileCloseQuestion(t: Translate, path: string): ConfirmOptions {
  return {
    title: t('skills.ownFiles.close.title', { path: isolate(path) }),
    message: t('skills.ownFiles.close.message'),
    confirmLabel: t('skills.ownFiles.close.confirm'),
    cancelLabel: t('skills.ownFiles.close.stay'),
    variant: 'danger',
  };
}
