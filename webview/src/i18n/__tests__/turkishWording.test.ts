import { describe, expect, it } from 'vitest';
import { resources } from './allCatalogs';

/**
 * The Turkish catalogs speak with one voice: the app says "siz" to the user and
 * names one thing with one word. `../TURKISH.md` is the guide; this test fails on
 * the forms and words it rules out, so a new string cannot bring "sen" or a
 * second term back.
 */

/**
 * Strings in the user's own voice: a starter, a quick request or an example
 * prompt put into the composer as the user's message, and the message Fix in a
 * chat writes for the user. They speak to the agent, not to the user.
 */
const USER_VOICE: readonly RegExp[] = [
  /^chat:starters\.[^.]+\.prompt$/,
  /^chat:suggestedCommands\.(?:explain|refactor|test|fix)$/,
  /^chat:gettingStarted\.steps\.message\.draft$/,
  /^guide:topics\.[^.]+\.draft$/,
  /^tasks:examples\.[^.]+\.prompt$/,
  /^board:fix\.message\./,
];

/** A letter on neither side: `\b` knows no Turkish letters. */
const L = String.raw`\p{L}`;

interface Rule {
  readonly name: string;
  readonly pattern: RegExp;
  /** The texts the rule does not speak of. */
  readonly except?: RegExp;
}

const ADDRESS: readonly Rule[] = [
  { name: 'sen pronoun', pattern: new RegExp(`(?<!${L})(?:sen|seni|sana|senin|seninle|sende|senden|sence)(?!${L})`, 'u') },
  { name: '-abilirsin / -amazsın', pattern: new RegExp(`(?:abilir|ebilir|amaz|emez)s[ıi]n(?!${L})`, 'u') },
  { name: '-iyorsun', pattern: new RegExp(`yorsun(?!${L})`, 'u') },
  { name: '-malısın', pattern: new RegExp(`(?:malı|meli)s[ıi]n(?!${L})`, 'u') },
  { name: 'misin?', pattern: new RegExp(`(?<!${L})(?:mısın|misin|musun|müsün)(?!${L})`, 'u') },
  { name: '-dığın / -acağın', pattern: new RegExp(`(?<=${L})(?:dığın|diğin|duğun|düğün|tığın|tiğin|tuğun|tüğün|cağın|ceğin)(?!${L})`, 'u') },
];

const TERMS: readonly Rule[] = [
  { name: 'kip (mod)', pattern: new RegExp(`(?<!${L})kip`, 'u') },
  { name: 'yetenek (beceri, or özellik)', pattern: /yetene[kğ]/u },
  { name: 'checkpoint (kontrol noktası)', pattern: new RegExp(`(?<![${L}_-])checkpoint(?![${L}_-])`, 'u') },
  { name: 'skill (beceri)', pattern: new RegExp(`(?<![${L}_-])skill(?![${L}_-]|\\.md)`, 'u') },
  { name: 'kanca (hook)', pattern: new RegExp(`(?<!${L})kanca`, 'u') },
  { name: 'plugin (eklenti)', pattern: new RegExp(`(?<![${L}_-])plugin(?![${L}_-]|s?\\.json)`, 'u') },
  { name: 'branch (dal)', pattern: new RegExp(`(?<![${L}_-])branch(?![${L}_-])`, 'u') },
  { name: 'chat (sohbet)', pattern: new RegExp(`(?<![${L}_-])chat(?![${L}_-]| completions)`, 'u') },
  { name: 'prompt (istem)', pattern: new RegExp(`(?<![${L}_-])prompt(?![${L}_-])`, 'u') },
  { name: 'English page name', pattern: /agents & models/u },
  { name: 'belirteç (token)', pattern: /belirte[çc]/u },
  { name: "jeton (token; the office's coin alone is a jeton)", pattern: new RegExp(`(?<!${L})jeton`, 'u'), except: /^office:/ },
  { name: 'ileti (mesaj)', pattern: new RegExp(`(?<!${L})ileti(?:ler${L}*|yi|ye|de|den|si|sini|nin|niz|nizi)?(?!${L})`, 'u') },
  { name: 'mesaj alanı, giriş alanı (mesaj kutusu)', pattern: /(?:mesaj|ileti|giriş|yazı|yazma) alanı|(?:sohbet|giriş|ileti|yazı) kutusu/u },
];

/** Placeholders, nesting, code, addresses and paths are not words of the sentence. */
function prose(text: string): string {
  return text
    .replace(/\{\{[^}]*\}\}/g, ' ')
    .replace(/\$t\([^)]*\)/g, ' ')
    .replace(/`[^`]*`/g, ' ')
    .replace(/<\/?\d+>/g, ' ')
    .replace(/https?:\/\/\S+/g, ' ')
    .replace(/\S*[/\\]\S*/g, ' ')
    .toLocaleLowerCase('tr');
}

/** "oturum" is the word for signing in and for nothing else. */
function chatSenseOfOturum(text: string): boolean {
  for (const match of text.matchAll(new RegExp(`(?<!${L})oturum${L}*`, 'gu'))) {
    const after = text.slice(match.index + match[0].length, match.index + match[0].length + 40).split(/[.?!;:\n]/)[0];
    if (!new RegExp(`(?<!${L})(?:aç|kapa)`, 'u').test(after)) return true;
  }
  return false;
}

function leaves(node: unknown, path: string, out: Array<[string, string]>): void {
  if (typeof node === 'string') {
    out.push([path, node]);
  } else if (Array.isArray(node)) {
    node.forEach((child, index) => leaves(child, `${path}.${index}`, out));
  } else if (node && typeof node === 'object') {
    for (const [key, child] of Object.entries(node)) leaves(child, path ? `${path}.${key}` : key, out);
  }
}

function turkishStrings(): Array<[string, string]> {
  const out: Array<[string, string]> = [];
  for (const [namespace, catalog] of Object.entries(resources.tr)) {
    const strings: Array<[string, string]> = [];
    leaves(catalog, '', strings);
    for (const [path, text] of strings) out.push([`${namespace}:${path}`, text]);
  }
  return out;
}

describe('the Turkish catalogs', () => {
  const strings = turkishStrings();

  it('are loaded', () => {
    expect(strings.length).toBeGreaterThan(1000);
  });

  it('say siz to the user, never sen', () => {
    const found = strings
      .filter(([key]) => !USER_VOICE.some((pattern) => pattern.test(key)))
      .flatMap(([key, text]) => {
        const words = prose(text);
        return ADDRESS.filter((rule) => rule.pattern.test(words)).map((rule) => `${key} (${rule.name}): ${text}`);
      });
    expect(found).toEqual([]);
  });

  it('name one thing with one word', () => {
    const found = strings.flatMap(([key, text]) => {
      const words = prose(text);
      const broken = TERMS.filter((rule) => rule.pattern.test(words) && !rule.except?.test(key)).map((rule) => rule.name);
      if (chatSenseOfOturum(words)) broken.push('oturum (sohbet, or oturum aç)');
      return broken.map((name) => `${key} (${name}): ${text}`);
    });
    expect(found).toEqual([]);
  });

  it('keep the user-voice prompts the agent receives', () => {
    const kept = strings.filter(([key]) => USER_VOICE.some((pattern) => pattern.test(key)));
    expect(kept.length).toBeGreaterThan(0);
  });
});
