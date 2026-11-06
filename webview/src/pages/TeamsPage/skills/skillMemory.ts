import type { NativeSkillDetail } from '@/shared';
import { createEditorMemory } from '../editorMemory';
import type { SkillForm } from './skillRules';

/** What the skill editor keeps between two of its mounts: see `../editorMemory.ts`. */
const memory = createEditorMemory<SkillForm, NativeSkillDetail>();

/** The key of a new skill's draft: no skill name can be empty. */
export const NEW_SKILL_KEY = '';

export const {
  keepDraft: keepSkillDraft,
  takeDraft: takeSkillDraft,
  dropDraft: dropSkillDraft,
  handOver: handOverSkill,
  peekHandover: peekSkillHandover,
  dropHandover: dropSkillHandover,
} = memory;
