'use strict';

/**
 * Saving an editor to JSON and loading it back. The format is described in README.md.
 */

const { createEditor } = require('./editor');

const FORMAT_VERSION = 2;

/**
 * @param {import('./editor').Editor} editor
 * @returns {string} The editor as JSON, history included.
 */
function serialize(editor) {
  return JSON.stringify({
    version: FORMAT_VERSION,
    log: editor.log,
    selection: editor.selection,
    updatedAt: editor.updatedAt,
    history: editor._saveHistory(),
  });
}

/**
 * A new editor from what `serialize` wrote (format version 1 or 2).
 *
 * @param {string} json
 * @param {object} [options] Options of `createEditor` other than `log` and `selection`, which come
 *   from the file.
 * @returns {import('./editor').Editor}
 * @throws {Error} when the format version is not one this version reads.
 */
function deserialize(json, options = {}) {
  const data = JSON.parse(json);
  if (!data || (data.version !== 1 && data.version !== 2)) {
    throw new Error(`unsupported format version: ${data && data.version}`);
  }
  if (!Array.isArray(data.log)) throw new TypeError('the log must be an array');
  const editor = createEditor({ ...options, log: data.log, selection: data.selection });
  editor.updatedAt = data.updatedAt ?? null;
  if (data.version === 2) editor._restoreHistory(data.history);
  return editor;
}

module.exports = { serialize, deserialize, FORMAT_VERSION };
