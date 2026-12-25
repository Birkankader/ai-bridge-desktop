import { describe, expect, it } from 'vitest';
import { searchItems, type SearchText } from '../textSearch';

const texts: Record<string, SearchText> = {
  sound: { label: 'Bildirim sesi', keywords: 'notification sound', rest: 'Bir tur bitince çalar.' },
  title: { label: ['Sohbet başlıkları', 'Chat titles'], rest: 'İlk mesajdan bir başlık yazılır.' },
  language: { label: ['Arayüz dili', 'Interface language'], keywords: 'türkçe english' },
  commands: { label: 'Komutlarınız', rest: 'Kendi / komutlarınız.' },
  environment: { label: 'Komut ortamı', keywords: 'env', rest: 'Komutlara verilen değişkenler.' },
  memory: { label: 'Bellek kullanımı', keywords: 'ram cpu' },
  privacy: { label: 'Gizlilik', rest: 'Program hiçbir veri göndermez.' },
};
const search = (query: string) => searchItems(Object.keys(texts), query, id => texts[id]);
const find = (query: string) => search(query).items;

describe('searchItems', () => {
  it('does not mind case, accents or a dotless ı', () => {
    for (const query of ['GİZLİLİK', 'gizlilik', 'Gizlilik', 'gızlılık']) expect(find(query)).toEqual(['privacy']);
  });

  it('knows a word with another Turkish ending, in the query or in the text', () => {
    expect(find('bildirimleri')).toEqual(['sound']);
    expect(find('başlık')).toEqual(['title']);
    expect(find('sohbetin başlığını')).toEqual(['title']);
    expect(find('dilini')).toEqual(['language']);
  });

  it('knows an ending after an apostrophe, a noun that loses its vowel and an English plural in -ies', () => {
    const items: Record<string, SearchText> = {
      servers: { label: 'MCP sunucuları' }, rules: { label: 'İzin kuralları' }, folder: { label: 'Config directory' }, dark: { label: 'Koyu tema' },
    };
    const first = (query: string) => searchItems(Object.keys(items), query, id => items[id]);
    for (const query of ["mcp'yi", "MCP'yi kur", 'mcp’nin', "MCP'dekiler"]) expect(first(query), query).toEqual({ items: ['servers'], close: false });
    expect(first('izni')).toEqual({ items: ['rules'], close: false });
    expect(first('directories')).toEqual({ items: ['folder'], close: false });
  });

  it('does not take two words for one because their first letters are the same', () => {
    const items: Record<string, SearchText> = { source: { label: 'Source files' }, sound: { label: 'Sound' } };
    expect(searchItems(Object.keys(items), 'sound', id => items[id]).items).toEqual(['sound']);
    const turkish: Record<string, SearchText> = { stable: { label: 'Kararlı' }, dark: { label: 'Karanlık' }, plan: { label: 'Kar' } };
    expect(searchItems(Object.keys(turkish), 'karanlığı', id => turkish[id]).items).toEqual(['dark', 'plan']);
    const english: Record<string, SearchText> = { computer: { label: 'Computer use' }, company: { label: 'Company servers' } };
    expect(searchItems(Object.keys(english), 'company', id => english[id]).items).toEqual(['company']);
  });

  it('never lets the verb of a wish or a filler word hide a match', () => {
    for (const query of ['dili değiştir', 'change the language', 'arayüz dili nasıl ayarlanır', 'language settings',
      'dili değiştirmek', 'dili nasıl değiştiririm', 'dili değiştirebilir miyim', 'dili değiştirir misin', 'dili değiştireyim',
      'changing the language', 'I want this language', "don't change the language"]) {
      expect(find(query)[0], query).toBe('language');
      expect(search(query).close, query).toBe(false);
    }
  });

  it('takes the last word for a wish while it is still being typed', () => {
    for (const query of ['sesi k', 'sesi kap', 'sesi kapa']) expect(search(query), query).toEqual({ items: ['sound'], close: false });
  });

  it('puts a name before a keyword and a keyword before a description, and a name that is all of it first', () => {
    expect(find('ram')).toEqual(['memory']);
    expect(find('komut')).toEqual(['commands', 'environment']);
  });

  it('puts a keyword that is the word itself before a name that only shares its stem', () => {
    const items: Record<string, SearchText> = { sync: { label: 'Uygulanacak model' }, awake: { label: 'Bilgisayarı açık tut', keywords: 'uyku sleep' } };
    expect(searchItems(Object.keys(items), 'uyku', id => items[id]).items[0]).toBe('awake');
  });

  it('puts a name with the words side by side before one that has them apart', () => {
    const items: Record<string, SearchText> = { apart: { label: 'Files that open in a tab' }, together: { label: 'Open files with' } };
    expect(searchItems(Object.keys(items), 'open files', id => items[id]).items).toEqual(['together', 'apart']);
  });

  it('reads words joined by a slash or a plus as words of their own', () => {
    const items: Record<string, SearchText> = { theme: { label: 'Tema', rest: 'Açık/koyu görünüm' }, send: { label: 'Göndermek için Enter', keywords: 'ctrl enter' }, fix: { label: '/fix' } };
    const found = (query: string) => searchItems(Object.keys(items), query, id => items[id]).items;
    expect(found('koyu')).toEqual(['theme']);
    expect(found('açık/koyu')).toEqual(['theme']);
    expect(found('ctrl + enter')).toEqual(['send']);
    expect(found('ctrl+enter')).toEqual(['send']);
    expect(found('/fix')).toEqual(['fix']);
  });

  it('wants every word, and offers the nearest, said to be only near, when none has them all', () => {
    expect(search('komut env')).toEqual({ items: ['environment'], close: false });
    expect(search('komut bildirim')).toEqual({ items: expect.arrayContaining(['commands', 'environment', 'sound']), close: true });
    expect(search('gizlilk')).toEqual({ items: ['privacy'], close: true });
    expect(search('qqqq')).toEqual({ items: [], close: true });
  });

  it('does not mind punctuation, in the query or in the text', () => {
    const items: Record<string, SearchText> = { secrets: { label: 'Files the agent never reads', keywords: '.env *.pem ~/.ssh' }, phone: { label: 'Telefon' } };
    const found = (query: string) => searchItems(Object.keys(items), query, id => items[id]);
    for (const query of ['.env', '*.pem', '~/.ssh', '"env"', '.env\'i']) expect(found(query), query).toEqual({ items: ['secrets'], close: false });
    expect(found('telefon?')).toEqual({ items: ['phone'], close: false });
    expect(found('...')).toEqual({ items: [], close: false });
  });

  it('finds nothing for an empty query, and takes a lone wish for the question', () => {
    expect(search('   ')).toEqual({ items: [], close: false });
    expect(searchItems(['a', 'b'], 'kapat', id => ({ label: id === 'a' ? 'Kapat' : 'Aç' })).items).toEqual(['a']);
  });
});
