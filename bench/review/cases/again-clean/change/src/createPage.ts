import { type Page, type PageStore } from "./pages.js";
import { slugOf } from "./slug.js";

/** Adds a page under an address made from its title, with a number when the address is taken. */
export async function createPage(store: PageStore, title: string): Promise<Page> {
  const base = slugOf(title);
  let slug = base;
  for (let next = 2; await store.has(slug); next += 1) {
    slug = `${base}-${next}`;
  }
  const page = { slug, title };
  await store.add(page);
  return page;
}
