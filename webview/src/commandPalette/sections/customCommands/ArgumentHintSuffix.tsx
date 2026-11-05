/**
 * The muted hint after a command's name in the `/` panel (a skill's `argument-hint`), such as
 * `<version> [notes]`. It is the author's text, so its direction follows its own script.
 */
export function ArgumentHintSuffix({ hint }: { hint: string }) {
  return <span dir="auto" className="text-text-tertiary">{hint}</span>;
}
