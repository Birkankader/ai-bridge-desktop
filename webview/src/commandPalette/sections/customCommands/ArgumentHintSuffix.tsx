/**
 * The muted hint after a command's name in the `/` panel (a skill's `argument-hint`), such as
 * `<version> [notes]`. It is the author's text, so its direction follows its own script.
 */
export function ArgumentHintSuffix({ hint }: { hint: string }) {
  // Truncated: the hint is the author's text, and a long one must not widen the name column.
  return <span dir="auto" title={hint} className="inline-block max-w-[14rem] truncate align-bottom text-text-tertiary">{hint}</span>;
}
