import type { ConfirmOptions } from '@/components/ConfirmDialog/useConfirmDialog';

/**
 * Filling an editor from a model's draft without losing what the user typed. A field the user left
 * as it was on a new item takes the draft's value at once; a field the user already changed is
 * replaced only when they say so. The editor asks; this works out what there is to ask about.
 */

type Translate = (key: string, options?: Record<string, unknown>) => string;

/** Whether the draft may replace the fields the user already wrote ([fields]: their labels). */
export function draftReplaceQuestion(t: Translate, fields: string[]): ConfirmOptions {
  return {
    title: t('draft.replace.title'),
    message: t('draft.replace.message', { fields: fields.join(', ') }),
    confirmLabel: t('draft.replace.confirm'),
    cancelLabel: t('draft.replace.keep'),
  };
}

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

export interface DraftFill<Form> {
  /** The fields the user changed that the draft would replace with something else. */
  conflicts: Array<keyof Form>;
  /** The form with every field the draft offers. */
  all: Form;
  /** The form with the draft's fields only where the user had changed nothing. */
  onlyUntouched: Form;
}

/**
 * [proposal] holds only the fields the draft offers (an absent key offers nothing). [blank] is the
 * form of a new item before any typing: a field equal to it was not the user's doing.
 */
export function fillFromDraft<Form extends object>(form: Form, blank: Form, proposal: Partial<Form>): DraftFill<Form> {
  const keys = (Object.keys(proposal) as Array<keyof Form>).filter(key => proposal[key] !== undefined);
  const touched = (key: keyof Form) => !same(form[key], blank[key]);
  const conflicts = keys.filter(key => touched(key) && !same(form[key], proposal[key]));
  const all = { ...form };
  const onlyUntouched = { ...form };
  for (const key of keys) {
    all[key] = proposal[key] as Form[keyof Form];
    if (!touched(key)) onlyUntouched[key] = proposal[key] as Form[keyof Form];
  }
  return { conflicts, all, onlyUntouched };
}
