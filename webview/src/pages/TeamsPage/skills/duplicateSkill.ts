import {
  MessageType,
  type NativeSkillDetail,
  type NativeSkillFileContent,
  type NativeSkillFileSaved,
  type NativeSkillSaved,
} from '@/shared';
import { copyBase, freeFileName } from '../fileNames';
import { skillCopyContent } from './skillRules';
import type { Skills } from './useSkills';

export interface SkillCopy {
  /** The create's answer, with the copy as it is after its files were written. */
  saved: NativeSkillSaved;
  /** The files that were not copied: not text, over the limit, or refused. */
  left: string[];
}

/**
 * A copy of a saved skill under a free name: `SKILL.md` from its fields, then each of its own text
 * files read and written again. A file the app does not open (not text, over the limit) cannot go
 * through it, and is named in `left` for the user to bring over by hand. [unavailable] is the
 * refusal when the skill does not load, since a copy is made from its fields.
 */
export async function duplicateSkill(
  send: Skills['send'],
  detail: NativeSkillDetail,
  names: string[],
  unavailable: string,
): Promise<SkillCopy> {
  const content = skillCopyContent(detail);
  if (!content) throw new Error(unavailable);
  const name = freeFileName(names, copyBase(detail.name));
  const saved = await send<NativeSkillSaved>(MessageType.CREATE_NATIVE_SKILL, { name, ...content });
  let skill = saved.skill;
  const left: string[] = [];
  for (const file of detail.files) {
    if (!file.text || file.tooLarge) {
      left.push(file.path);
      continue;
    }
    try {
      const read = await send<NativeSkillFileContent>(MessageType.GET_NATIVE_SKILL_FILE, { name: detail.name, path: file.path });
      const written = await send<NativeSkillFileSaved>(MessageType.UPDATE_NATIVE_SKILL_FILE, { name, path: file.path, content: read.content });
      skill = written.skill;
    } catch {
      left.push(file.path);
    }
  }
  return { saved: { ...saved, skill }, left };
}
