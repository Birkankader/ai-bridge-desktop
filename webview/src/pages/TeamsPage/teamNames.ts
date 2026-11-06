import type { NativeTeamTemplate } from '@/shared';

/** The most tasks of one team that can work at once (the same bound as the setting). */
export const MOST_AT_ONCE = 8;

/** A name no team has yet: [base], else [base] 2, [base] 3 and so on. */
export function freeName(templates: NativeTeamTemplate[], base: string): string {
  const taken = new Set(templates.map(template => template.name.toLowerCase()));
  if (!taken.has(base.toLowerCase())) return base;
  let n = 2;
  while (taken.has(`${base} ${n}`.toLowerCase())) n += 1;
  return `${base} ${n}`;
}
