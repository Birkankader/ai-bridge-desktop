import type { NativeProviderProfile } from '@/shared';

/**
 * The listed models a chat can run on: all but the ones the profile names for code search and for
 * speech, which answer no chat. What is chosen stays listed whatever it is, so a list never hides
 * the model in use. It narrows an offer only: an ID the user types is never held against it.
 */
export function chatModels(
  listed: string[],
  profile: Pick<NativeProviderProfile, 'embeddingModel' | 'transcriptionModel'> | null | undefined,
  ...chosen: (string | null | undefined)[]
): string[] {
  const other = [profile?.embeddingModel, profile?.transcriptionModel];
  return listed.filter((model) => chosen.includes(model) || !other.includes(model));
}
