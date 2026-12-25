import { foldText, searchItems, type SearchResult } from '@/utils/textSearch';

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
  const haystack = foldText(text);
  let total = 0;
  for (const word of foldText(query).split(/\s+/).filter(Boolean)) {
    const score = scoreWord(word, haystack);
    if (score === null) return null;
    total += score;
  }
  return total;
}

export interface Searchable {
  label: string;
  /** Its name in the app's other languages, as a guide or a habit has it. */
  otherNames?: string[];
  /** Words that find this item but are not shown. */
  keywords?: string;
  /** What it says of itself and where it is: finds the item after a name or a keyword. */
  description?: string;
  /** Left out until the query asks for it. */
  searchOnly?: boolean;
}

/**
 * The items for [query], best first and otherwise in their own order. An empty query lists all but
 * the search-only. Whole words first, as every search of the app reads them, and the nearest rows when
 * none has them all; only when nothing is near either, the letters of a name in order ("nwin"), the
 * rows listed without a query first. Never the letters of a description, where any few are in order
 * somewhere.
 */
export function filterPalette<T extends Searchable>(items: readonly T[], query: string): SearchResult<T> {
  if (!query.trim()) return { items: items.filter(item => !item.searchOnly), close: false };
  const found = searchItems(items, query, item => ({
    label: [item.label, ...(item.otherNames ?? [])],
    keywords: item.keywords,
    rest: item.description,
  }));
  if (found.items.length > 0) return found;
  const scattered = items
    .map((item, index) => ({ item, index, score: fuzzyScore(query, item.label) }))
    .filter((each): each is { item: T; index: number; score: number } => each.score !== null)
    .sort((a, b) => Number(a.item.searchOnly ?? false) - Number(b.item.searchOnly ?? false) || b.score - a.score || a.index - b.index)
    .map(({ item }) => item);
  return scattered.length > 0 ? { items: scattered, close: false } : found;
}
