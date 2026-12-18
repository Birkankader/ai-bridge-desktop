'use strict';

/**
 * Saving an editor to JSON and loading it back. The format is described in README.md.
 */

const { createEditor } = require('./editor');

const FORMAT_VERSION = 1;

/**
 * @param {import('./editor').Editor} editor
 * @returns {string} The editor as JSON.
 */
function serialize(editor) {
  return JSON.stringify({
    version: FORMAT_VERSION,
    log: editor.log,
    selection: editor.selection,
    updatedAt: editor.updatedAt,
  });
}

/**
 * A new editor from what `serialize` wrote.
 *
 * @param {string} json
 * @param {object} [options] Options of `createEditor` other than `log` and `selection`, which come
 *   from the file.
 * @returns {import('./editor').Editor}
 * @throws {Error} when the format version is not one this version reads.
 */
function deserialize(json, options = {}) {
  const data = JSON.parse(json);
  if (!data || data.version !== FORMAT_VERSION) {
    throw new Error(`unsupported format version: ${data && data.version}`);
  }
  if (!Array.isArray(data.log)) throw new TypeError('the log must be an array');
  const editor = createEditor({ ...options, log: data.log, selection: data.selection });
  editor.updatedAt = data.updatedAt ?? null;
  return editor;
}

module.exports = { serialize, deserialize, FORMAT_VERSION };
