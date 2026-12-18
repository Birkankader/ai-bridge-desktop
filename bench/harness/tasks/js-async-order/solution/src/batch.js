'use strict';

/**
 * Load every id with `loader`, at most `concurrency` at a time.
 *
 * Resolves to the results in the same order as `ids`, whatever order the loads finish in.
 * If any load rejects, the returned promise rejects with that error (the first one to happen),
 * and no new loads are started after it.
 *
 * @param {Array<string>} ids
 * @param {(id: string) => Promise<unknown>} loader
 * @param {{concurrency?: number}} [options]
 * @returns {Promise<unknown[]>}
 */
async function loadAll(ids, loader, { concurrency = 4 } = {}) {
  if (!Number.isInteger(concurrency) || concurrency < 1) {
    throw new RangeError('concurrency must be a positive integer');
  }
  const results = new Array(ids.length);
  let next = 0;
  let failed = false;
  let firstError;

  async function worker() {
    while (next < ids.length && !failed) {
      const index = next++;
      try {
        results[index] = await loader(ids[index]);
      } catch (error) {
        if (!failed) {
          failed = true;
          firstError = error;
        }
      }
    }
  }

  const workers = [];
  for (let i = 0; i < Math.min(concurrency, ids.length); i++) {
    workers.push(worker());
  }
  await Promise.all(workers);
  if (failed) {
    throw firstError;
  }
  return results;
}

/** Split `items` into chunks of `size`; the last chunk may be shorter. */
function chunk(items, size) {
  if (!Number.isInteger(size) || size < 1) {
    throw new RangeError('size must be a positive integer');
  }
  const out = [];
  for (let i = 0; i < items.length; i += size) {
    out.push(items.slice(i, i + size));
  }
  return out;
}

module.exports = { loadAll, chunk };
