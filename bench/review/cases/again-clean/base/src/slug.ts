/** The letters Turkish has beside the English ones, as an address writes them. */
const LETTERS: Record<string, string> = {
  ç: "c", ğ: "g", ı: "i", ö: "o", ş: "s", ü: "u",
};

/** A title as a part of an address: lower-case letters, digits and single dashes. */
export function slugOf(title: string): string {
  return title
    .toLocaleLowerCase("tr-TR")
    .replace(/[çğıöşü]/g, (letter) => LETTERS[letter])
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
}
