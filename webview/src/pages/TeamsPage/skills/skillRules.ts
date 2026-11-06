import type { NativeSkillDetail, NativeSkillFields, NativeSkillFile } from '@/shared';
import { kib, lf, utf8Bytes } from '../fileNames';

/**
 * The limits the core checks on a skill, repeated here only to count and to warn while the user
 * types: the core's refusal is still what decides. A saved skill brings the file limits with it
 * (`limits`); these are for one not saved yet.
 */
export const MAX_SKILL_DESCRIPTION = 1024;
export const MAX_ARGUMENT_HINT = 200;
export const MAX_ALLOWED_TOOLS = 32;
export const MAX_ALLOWED_TOOL = 128;
export const DEFAULT_SKILL_LIMITS: NativeSkillDetail['limits'] = { files: 64, depth: 4, fileBytes: 128 * 1024, skillBytes: 48 * 1024 };

/** The two folders a skill's own files live in. */
export const BUNDLE_FOLDERS = ['references', 'scripts'] as const;
export type BundleFolder = (typeof BUNDLE_FOLDERS)[number];

/** The base of a new skill's name (a folder name, so never translated). */
export const NEW_SKILL_NAME = 'new-skill';

/** Where `$ARGUMENTS` stands in a skill's instructions: the words typed after `/name`. */
export const ARGUMENTS = '$ARGUMENTS';

/** A character a one-line value (the argument hint, an allowed tool) cannot hold. */
// eslint-disable-next-line no-control-regex
export const hasControlChars = (text: string): boolean => /[\u0000-\u001f\u007f-\u009f]/.test(text);

/** The editor's form: the skill's fields and its name (the folder's and the frontmatter's). */
export interface SkillForm {
  name: string;
  description: string;
  instructions: string;
  /** "The agent can use it by itself": false writes `disable-model-invocation: true`. */
  modelInvocable: boolean;
  /** "Show it as a / command": false writes `user-invocable: false`. */
  userInvocable: boolean;
  /** Empty for none. */
  argumentHint: string;
  allowedTools: string[];
}

export function skillFormOf(detail: NativeSkillDetail): SkillForm {
  return {
    name: detail.name,
    description: detail.description,
    instructions: lf(detail.instructions),
    modelInvocable: detail.modelInvocable,
    userInvocable: detail.userInvocable,
    argumentHint: detail.argumentHint ?? '',
    allowedTools: [...detail.allowedTools],
  };
}

export function emptySkillForm(name: string): SkillForm {
  return { name, description: '', instructions: '', modelInvocable: true, userInvocable: true, argumentHint: '', allowedTools: [] };
}

/** What a create or an update sends for the form's fields. */
export function skillFieldsOf(form: SkillForm): NativeSkillFields {
  return {
    description: form.description,
    instructions: form.instructions,
    modelInvocable: form.modelInvocable,
    userInvocable: form.userInvocable,
    argumentHint: form.argumentHint.trim() || null,
    allowedTools: form.allowedTools,
  };
}

const sameList = (a: string[], b: string[]) => a.length === b.length && a.every((item, index) => item === b[index]);

export function sameSkillForm(a: SkillForm, b: SkillForm): boolean {
  return a.name === b.name
    && a.description === b.description
    && lf(a.instructions) === lf(b.instructions)
    && a.modelInvocable === b.modelInvocable
    && a.userInvocable === b.userInvocable
    && a.argumentHint === b.argumentHint
    && sameList(a.allowedTools, b.allowedTools);
}

/**
 * What a copy of a saved skill is made from: its fields. A copy has another name, and the
 * frontmatter's name must be the folder's, so a copy is never the exact text; a skill that does not
 * load has no fields to copy.
 */
export function skillCopyContent(detail: NativeSkillDetail): NativeSkillFields | null {
  return detail.problem ? null : skillFieldsOf(skillFormOf(detail));
}

/** The frontmatter the editor writes for these fields, as a new file has it (the core keeps a saved file's other lines). */
function head(form: SkillForm): string {
  const lines = ['---', `name: ${form.name}`, `description: ${form.description}`];
  if (!form.modelInvocable) lines.push('disable-model-invocation: true');
  if (!form.userInvocable) lines.push('user-invocable: false');
  if (form.argumentHint.trim()) lines.push(`argument-hint: ${form.argumentHint.trim()}`);
  if (form.allowedTools.length > 0) lines.push(`allowed-tools: ${form.allowedTools.join(', ')}`);
  lines.push('---', '', '');
  return lines.join('\n');
}

/**
 * About how large `SKILL.md` is with this form, in bytes: a saved file's own size with the changed
 * fields and instructions put in, else the file a new skill gets. The core counts the real bytes.
 */
export function skillFileBytes(form: SkillForm, saved: { text: string | null; instructions: string; form: SkillForm } | null): number {
  const body = utf8Bytes(form.instructions) + 1;
  if (!saved?.text) return utf8Bytes(head(form)) + body;
  const savedBody = utf8Bytes(saved.instructions) + 1;
  return utf8Bytes(saved.text) - savedBody - utf8Bytes(head(saved.form)) + utf8Bytes(head(form)) + body;
}

/** A skill's own files as a tree: a folder holds folders and files, both sorted by name. */
export interface FileFolder {
  name: string;
  /** From the skill's folder, with `/` (`references/sub`). */
  path: string;
  folders: FileFolder[];
  files: NativeSkillFile[];
}

/** The files under each of `references/` and `scripts/` that has any, in that order. */
export function fileTree(files: NativeSkillFile[]): FileFolder[] {
  const roots: FileFolder[] = [];
  const folderAt = (parts: string[]): FileFolder => {
    let level = roots;
    let folder: FileFolder | undefined;
    parts.forEach((part, index) => {
      const path = parts.slice(0, index + 1).join('/');
      folder = level.find(item => item.name === part);
      if (!folder) {
        folder = { name: part, path, folders: [], files: [] };
        level.push(folder);
      }
      level = folder.folders;
    });
    return folder as FileFolder;
  };
  for (const file of files) {
    const parts = file.path.split('/');
    if (parts.length < 2) continue;
    folderAt(parts.slice(0, -1)).files.push(file);
  }
  const sort = (folders: FileFolder[]) => {
    folders.sort((a, b) => a.name.localeCompare(b.name));
    for (const folder of folders) {
      folder.files.sort((a, b) => a.path.localeCompare(b.path));
      sort(folder.folders);
    }
  };
  sort(roots);
  // The two roots keep their own order, references first.
  return roots.sort((a, b) => BUNDLE_FOLDERS.indexOf(a.name as BundleFolder) - BUNDLE_FOLDERS.indexOf(b.name as BundleFolder));
}

/** A file's size in KiB for a list: at least 0.1 for a file that is not empty, so no file reads as nothing. */
export const sizeOf = (bytes: number): string => (bytes === 0 ? '0' : kib(Math.max(bytes, 103)));

/** The last part of a path. */
export const baseName = (path: string): string => path.slice(path.lastIndexOf('/') + 1);

/** The path of `SKILL.md` in a skill's folder, with the folder's own separator. */
export function skillFilePath(folder: string): string {
  const separator = folder.includes('\\') ? '\\' : '/';
  return `${folder.replace(/[\\/]+$/, '')}${separator}SKILL.md`;
}
