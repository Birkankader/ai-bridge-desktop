/**
 * Search over short texts (a setting, a palette entry, a guide topic) that takes a query the way
 * people type it: any case, no accents, Turkish endings ("bildirimleri", "temayı") and the verb of
 * the wish in it ("dili değiştir", "disable office"). One matcher for every search box that finds
 * a place in the app, so the same words find the same thing everywhere.
 */

/** What a query and a text are compared in: lower case, no accents, a dotless ı as i. */
export function foldText(text: string): string {
  return text.toLocaleLowerCase('tr').normalize('NFD').replace(/\p{M}/gu, '').replace(/ı/g, 'i');
}

/** {@link foldText} with every letter in its place, for what marks the letters it found. */
export function foldInPlace(text: string): string {
  return Array.from(text, (letter) => {
    const folded = foldText(letter);
    return folded.length === letter.length ? folded : letter;
  }).join('');
}

/** The texts one thing is found by, the closest to its name first. */
export interface SearchText {
  /** Its name; one for each language it is found in. */
  label: string | readonly string[];
  /** Other words people use for it, never shown. */
  keywords?: string;
  /** Its description and where it lives: found, but under a name or a keyword. */
  rest?: string;
}

const list = (words: string) => new Set(words.split(' '));

/** Words that say nothing about what is looked for. */
const FILLER = list('ile icin ve veya ya da de bir bu su o ne nasil nerede nereden nereye neden kadar gibi cok daha en ben beni bana benim '
  + 'mi mu misin misiniz musun musunuz miyim muyum miyiz muyuz '
  + 'hangi the a an to of for how do does dont doesnt i my me in on off at is it its with and or where what when can cant please '
  + 'this that these them they their there then than '
  + 'ayar ayari ayarlar ayarlari setting settings option options secenek secenegi');

/** What people want done with it: such a word may help the order, it never hides a match. */
const WISH = list('ac acma acilsin kapat kapatma degistir degistirme ekle ekleme sil silme kaldir temizle kur kurma sec secme yap yapma ayarla '
  + 'goster gosterme gizle bul kullan duzenle yonet gir koy durdur olsun olmasin gelsin gelmesin calsin calmasin ciksin cikmasin istiyorum istemiyorum '
  + 'change set turn enable disable add remove delete clear open close show hide edit use make manage choose select switch stop find see get want');

/** What such a verb ends in inside a sentence: kapatmak, kapatırım, kapatabilir miyim, nasıl silinir, changing. */
const WISH_ENDINGS = 'mek mak meyi mayi mesi masi irim urum erim arim rim ayim eyim abilir ebilir ilir ulur inir unur nir ir ing'.split(' ');

const isWish = (word: string) => WISH.has(word) || WISH_ENDINGS.some((ending) => {
  const verb = word.slice(0, -ending.length);
  return word.endsWith(ending) && (WISH.has(verb) || (ending === 'ing' && WISH.has(`${verb}e`)));
});
/** The start of such a verb, as it stands while it is typed: "bildirimleri kap". */
const startsWish = (word: string) => [...WISH].some(verb => verb.startsWith(word));

/** Turkish endings as they look folded, with the English plural and verb forms. */
const ENDINGS = ('ler lar imiz umuz iniz unuz miz muz niz nuz im um in un si su nin nun yi yu ye ya de da te ta den dan ten tan '
  + 'nde nda nden ndan ne na ni nu yle yla le la i u e a m n li lu siz suz lik luk ci cu ca ce ki '
  + 'mek mak me ma iyor uyor yor di du ti tu mis mus ecek acak ir ur er ar r mez maz sin sun ince inca unca ip up en an yen yan '
  + 'dik duk tik tuk meli mali se sa ken is us il ul dir dur tir tur t '
  + 's es ing ed').split(' ');

/** Endings of one consonant stand after a vowel only: "tema-n" is one, the d of "sound" is not. */
const AFTER_VOWEL = list('m n r t');
/** Endings that make a word of a whole one. */
const MAKES_WORD = list('lik luk li lu siz suz');
/** Nouns that lose their last vowel before an ending: izin and izni, metin and metni. */
const DROPS_VOWEL = list('izin isim resim metin sekil fikir akil kayit vakit nakit zihin emir sehir ozur');
const SHORTEST_STEM = 3;
const HARD: Record<string, string> = { g: 'k', b: 'p', d: 't' };
/** başlık and başlığı, kitap and kitabı are one word: a soft last letter counts as its hard one. */
const harden = (word: string) => (HARD[word[word.length - 1]] ? word.slice(0, -1) + HARD[word[word.length - 1]] : word);

const stems = new Map<string, readonly string[]>();

/** [word] and what is left of it without its endings: bildirimleri, bildirimler, bildirim. */
function stemsOf(word: string): readonly string[] {
  const known = stems.get(word);
  if (known) return known;
  const found = new Set([harden(word)]);
  if (/[^aeiou]ies$/.test(word)) found.add(`${word.slice(0, -3)}y`);
  // A Set hands out what is added while it is walked, so every ending under an ending is taken off too.
  // What stands before -lık, -lı and -sız is a whole word: kararlı is karar, not kara.
  const whole = new Set<string>();
  for (const stem of found) {
    for (const ending of ENDINGS) {
      if (stem.length - ending.length < SHORTEST_STEM || !stem.endsWith(ending)) continue;
      const left = stem.slice(0, -ending.length);
      if (AFTER_VOWEL.has(ending) && (whole.has(stem) || !/[aeiou]$/.test(left))) continue;
      if (MAKES_WORD.has(ending)) whole.add(harden(left));
      found.add(harden(left));
    }
    if (DROPS_VOWEL.has(stem)) found.add(stem.slice(0, -2) + stem.slice(-1));
  }
  const result = [...found].sort((a, b) => b.length - a.length);
  if (stems.size > 5000) stems.clear();
  stems.set(word, result);
  return result;
}

interface Field {
  text: string;
  /** Its words with a space around each, so " font" is the start of one. */
  spaced: string;
  words: string[];
}

const NOTHING: Field = { text: '', spaced: ' ', words: [] };

/** The words of a folded text: ".env" is env, "telefon?" is telefon, in a query as in a text. */
const wordsOf = (folded: string) => folded
  // An ending after an apostrophe is not a word: "MCP'yi" is mcp, "don't" says nothing.
  .replace(/\p{L}*n['’]t(?!\p{L})/gu, ' ')
  .replace(/([\p{L}\p{N}])['’]\p{L}+/gu, '$1')
  .replace(/[^\p{L}\p{N}@/+]+/gu, ' ').split(' ').filter(Boolean);
/** The words written as one in "light/dark" and "Ctrl+Enter"; none in "/fix". */
const partsOf = (word: string) => word.split(/[/+]+/).filter(Boolean);

function fieldOf(text: string | undefined): Field {
  if (!text) return NOTHING;
  const folded = foldText(text);
  const words = wordsOf(folded).flatMap(word => (/[@/+]/.test(word) ? [word, ...word.split(/[@/+]+/).filter(Boolean)] : [word]));
  return { text: folded, spaced: ` ${words.join(' ')} `, words };
}

/** Two long words with only this little in common are two words: "karanlık" and "kararlı" share "kar". */
const LEAST_SHARED = 0.5;

/** How long a stem [word] shares with a word of [field], as a part of the longer one; 0 when none. */
function sharedStem(word: string, field: Field): number {
  if (word.length < SHORTEST_STEM) return 0;
  let best = 0;
  const mine = stemsOf(word);
  for (const other of field.words) {
    if (other[0] !== word[0] || FILLER.has(other)) continue;
    const theirs = stemsOf(other);
    const shared = mine.find(stem => theirs.includes(stem));
    if (!shared) continue;
    const share = shared.length / Math.max(word.length, other.length);
    // One of the two words with nothing taken off is a word of its own, however short.
    if (share >= LEAST_SHARED || shared === mine[0] || shared === theirs[0]) best = Math.max(best, share);
  }
  return best;
}

/** Whether one letter more, less or other turns [a] into [b]. */
function oneSlip(a: string, b: string): boolean {
  if (Math.abs(a.length - b.length) > 1) return false;
  let at = 0;
  while (at < a.length && a[at] === b[at]) at += 1;
  const rest = (word: string, skip: number) => word.slice(at + skip);
  return rest(a, 1) === rest(b, 1) || rest(a, 1) === rest(b, 0) || rest(a, 0) === rest(b, 1);
}

/** From here on a word was in the name or the keywords, not only in the description. */
const NAMED = 30;

/**
 * How well one word fits: in the name beats in the keywords beats in the description, and in each
 * the word itself beats the same word with another ending, so "ram" finds the low-resource row
 * before a description that says "program".
 */
function wordScore(word: string, label: Field, keywords: Field, rest: Field): number {
  if (label.words.includes(word)) return 70;
  if (label.spaced.includes(` ${word}`)) return 60;
  if (keywords.words.includes(word)) return 59;
  const inLabel = sharedStem(word, label);
  if (inLabel) return 50 + 8 * inLabel;
  if (word.length >= 4 && label.text.includes(word)) return 48;
  if (keywords.spaced.includes(` ${word}`)) return 40;
  const inKeywords = sharedStem(word, keywords);
  if (inKeywords) return NAMED + 8 * inKeywords;
  if (rest.spaced.includes(` ${word}`)) return 20;
  const inRest = sharedStem(word, rest);
  if (inRest) return 10 + 8 * inRest;
  return word.length >= 4 && (keywords.text.includes(word) || rest.text.includes(word)) ? 9 : 0;
}

/** Whether the words asked for are the whole of a name; the first letters of a longer word ("pr") are not. */
function isAll(name: Field, needed: readonly string[]): boolean {
  return name.words.length > 0 && name.words.every(own =>
    needed.some(word => (own.startsWith(word) && word.length * 2 >= own.length) || sharedStem(word, { ...NOTHING, words: [own] }) > 0));
}

interface Query {
  text: string;
  needed: string[];
  wishes: string[];
}

function parse(query: string): Query {
  const text = foldText(query).trim();
  const typed = wordsOf(text).flatMap(word => (partsOf(word).length > 1 ? partsOf(word) : [word]));
  const words = typed.some(word => /[\p{L}\p{N}]/u.test(word)) ? typed.filter(word => /[\p{L}\p{N}]/u.test(word)) : typed;
  const said = words.filter(word => !FILLER.has(word));
  const wish = (word: string) => isWish(word) || (words.length > 1 && word === words[words.length - 1] && startsWish(word));
  const needed = said.filter(word => !wish(word));
  // "Ayarlar" or "kapat" alone is still a question.
  if (needed.length === 0) return { text, needed: said.length ? said : words, wishes: [] };
  return { text, needed, wishes: said.filter(wish) };
}

export interface SearchResult<T> {
  /** Best first; equals keep the order they were given in. */
  items: T[];
  /** Nothing has every word of the query: these have some of them, or a word one letter away. */
  close: boolean;
}

const CLOSE_LIMIT = 8;

/** The items that [query] finds, best first; the nearest ones when none has all its words. */
export function searchItems<T>(items: readonly T[], query: string, textOf: (item: T) => SearchText): SearchResult<T> {
  const { text, needed, wishes } = parse(query);
  if (needed.length === 0) return { items: [], close: false };
  const all = items.map((item, order) => {
    const texts = textOf(item);
    const names = typeof texts.label === 'string' ? [texts.label] : texts.label;
    return { item, order, names, label: fieldOf(names.join(' ')), keywords: fieldOf(texts.keywords), rest: fieldOf(texts.rest) };
  });
  const ranked = (found: Array<{ item: T; order: number; score: number }>) =>
    found.sort((a, b) => b.score - a.score || a.order - b.order).map(({ item }) => item);

  const matches: Array<{ item: T; order: number; score: number }> = [];
  for (const { item, order, names, label, keywords, rest } of all) {
    const scores = needed.map(word => wordScore(word, label, keywords, rest));
    if (scores.includes(0)) continue;
    const helped = wishes.reduce((sum, word) => sum + wordScore(word, label, keywords, rest) / 10, 0);
    // The name word for word, or the keywords, goes before the same words found apart.
    const phrase = text.includes(' ') ? (label.text.includes(text) ? 30 : keywords.text.includes(text) ? 10 : 0) : 0;
    // "Komutlarınız" is all about "komut"; "Komut kuralları" is about more than that.
    const whole = names.some(name => isAll(fieldOf(name), needed)) ? 20 : 0;
    matches.push({ item, order, score: scores.reduce((sum, score) => sum + score, 0) + helped + phrase + whole });
  }
  if (matches.length > 0) return { items: ranked(matches), close: false };

  const near = all.map(({ item, order, label, keywords, rest }) => ({
    item,
    order,
    scores: needed.map(word => {
      const score = wordScore(word, label, keywords, rest);
      if (score >= NAMED || word.length < 5) return score >= NAMED ? score : 0;
      return label.words.some(other => oneSlip(word, other)) ? 45 : keywords.words.some(other => oneSlip(word, other)) ? NAMED : 0;
    }),
  }));
  // A word that few things have says more than one that many have: in "telefondan bağlan" it is the
  // phone that names the setting, and a word that nothing has ("baksın") says nothing.
  const weights = needed.map((_, at) => {
    const having = near.filter(({ scores }) => scores[at] > 0).length;
    return having ? Math.log(1 + near.length / having) : 0;
  });
  const partly = near
    .map(({ item, order, scores }) => ({ item, order, score: scores.reduce((sum, score, at) => sum + score * weights[at], 0) }))
    .filter(({ score }) => score > 0);
  return { items: ranked(partly).slice(0, CLOSE_LIMIT), close: true };
}
