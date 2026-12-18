'use strict';

/**
 * The events that change a document. An event is a plain, frozen JSON value, so a log of events
 * can be saved as it is and replayed later.
 *
 * - `{ type: 'insert', at, text }` puts `text` (not empty) before offset `at`.
 * - `{ type: 'delete', from, to }` removes the text from offset `from` up to, not including, `to`;
 *   `from` is lower than `to`.
 * - `{ type: 'setTitle', title }` replaces the title.
 *
 * Offsets count UTF-16 code units, like JavaScript string indexes.
 *
 * @typedef {{ type: 'insert', at: number, text: string }
 *   | { type: 'delete', from: number, to: number }
 *   | { type: 'setTitle', title: string }} DocEvent
 */

function insertEvent(at, text) {
  return Object.freeze({ type: 'insert', at, text });
}

function deleteEvent(from, to) {
  return Object.freeze({ type: 'delete', from, to });
}

function titleEvent(title) {
  return Object.freeze({ type: 'setTitle', title });
}

function isOffset(value) {
  return Number.isInteger(value) && value >= 0;
}

/**
 * Check that `event` is well formed and fits `doc`.
 *
 * @param {unknown} event
 * @param {import('./document').Doc} doc
 * @throws {TypeError} when the event is malformed.
 * @throws {RangeError} when its offsets are outside the text of `doc`.
 */
function checkEvent(event, doc) {
  if (!event || typeof event !== 'object') throw new TypeError('an event must be an object');
  const length = doc.text.length;
  switch (event.type) {
    case 'insert':
      if (!isOffset(event.at) || typeof event.text !== 'string' || event.text === '') {
        throw new TypeError(`malformed insert event: ${JSON.stringify(event)}`);
      }
      if (event.at > length) throw new RangeError(`insert at ${event.at} is outside a text of length ${length}`);
      return;
    case 'delete':
      if (!isOffset(event.from) || !isOffset(event.to) || event.from >= event.to) {
        throw new TypeError(`malformed delete event: ${JSON.stringify(event)}`);
      }
      if (event.to > length) throw new RangeError(`delete up to ${event.to} is outside a text of length ${length}`);
      return;
    case 'setTitle':
      if (typeof event.title !== 'string') throw new TypeError(`malformed setTitle event: ${JSON.stringify(event)}`);
      return;
    default:
      throw new TypeError(`unknown event type: ${JSON.stringify(event.type)}`);
  }
}

module.exports = { insertEvent, deleteEvent, titleEvent, checkEvent };
