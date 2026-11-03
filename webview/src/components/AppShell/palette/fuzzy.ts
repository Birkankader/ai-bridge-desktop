/** Case and accents do not count, and a Turkish keyboard's dotless ı finds an English i. */
function fold(text: string): string {
  return text
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/ı/g, 'i');
}

const isWordStart = (text: string, index: number) => index === 0 || !/[\p{L}\p{N}]/u.test(text[index - 1]);

/** How well one word of the query fits [text], or null when its letters are not in [text] in order. */
function scoreWord(word: string, text: string): number | null {
  const found = text.indexOf(word);
  if (found === 0) return 1000 - text.length;
  if (found > 0) {
    let start = found;
    while (start >= 0 && !isWordStart(text, start)) start = text.indexOf(word, start + 1);
    return (start >= 0 ? 800 : 600) - text.length;
  }
  let score = 100;
  let at = -1;
  for (const letter of word) {
    const next = text.indexOf(letter, at + 1);
    if (next < 0) return null;
    if (next === at + 1) score += 8;
    if (isWordStart(text, next)) score += 12;
    score -= Math.min(next - at - 1, 6);
    at = next;
  }
  return score;
}

/** Higher is better; null is no match. Each space-separated word of [query] has to fit. */
export function fuzzyScore(query: string, text: string): number | null {
  const haystack = fold(text);
  let total = 0;
  for (const word of fold(query).split(/\s+/).filter(Boolean)) {
    const score = scoreWord(word, haystack);
    if (score === null) return null;
    total += score;
  }
  return total;
}

export interface Searchable {
  label: string;
  /** Words that find this item but are not shown. */
  keywords?: string;
  /** Left out until the query asks for it. */
  searchOnly?: boolean;
}

/** The items for [query], best first and otherwise in their own order. An empty query lists all but the search-only. */
export function filterPalette<T extends Searchable>(items: readonly T[], query: string): T[] {
  if (!query.trim()) return items.filter(item => !item.searchOnly);
  const scored: Array<{ item: T; score: number; index: number }> = [];
  items.forEach((item, index) => {
    const label = fuzzyScore(query, item.label);
    const keywords = item.keywords ? fuzzyScore(query, item.keywords) : null;
    // A keyword finds the item but never beats a label that says it.
    const score = label ?? (keywords === null ? null : keywords - 500);
    if (score !== null) scored.push({ item, score, index });
  });
  return scored.sort((a, b) => b.score - a.score || a.index - b.index).map(({ item }) => item);
}
