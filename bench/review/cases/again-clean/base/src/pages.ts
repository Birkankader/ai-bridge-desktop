export interface Page {
  slug: string;
  title: string;
}

export interface PageStore {
  has(slug: string): Promise<boolean>;
  /** Adds a page. Rejects with SlugTaken when another page has its slug (a unique index). */
  add(page: Page): Promise<void>;
}

export class SlugTaken extends Error {}
