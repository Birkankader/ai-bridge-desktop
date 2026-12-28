import { type Page, type PageStore, SlugTaken } from "./pages.js";
import { slugOf } from "./slug.js";

/** What a title without a letter or a digit is filed under. */
const NAMELESS = "page";

/** Adds a page under an address made from its title, with a number when the address is taken. */
export async function createPage(store: PageStore, title: string): Promise<Page> {
  const base = slugOf(title) || NAMELESS;
  for (let next = 1; ; next += 1) {
    const slug = next === 1 ? base : `${base}-${next}`;
    if (await store.has(slug)) {
      continue;
    }
    const page = { slug, title };
    try {
      await store.add(page);
      return page;
    } catch (error) {
      // Another page took the address since `has` was asked: the next number is tried.
      if (!(error instanceof SlugTaken)) {
        throw error;
      }
    }
  }
}
