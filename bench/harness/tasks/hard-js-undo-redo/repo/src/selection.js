'use strict';

/**
 * A selection: `anchor` is where it was started and `head` where it ends, the end that moves (the
 * caret). Both are offsets into the text, from 0 to its length. When they are equal the selection
 * is a caret. A head before the anchor is a backward selection. Selections are frozen values.
 *
 * @typedef {{ readonly anchor: number, readonly head: number }} Selection
 */

/**
 * @param {number} anchor
 * @param {number} [head] Defaults to `anchor` (a caret).
 * @returns {Selection}
 */
function makeSelection(anchor, head = anchor) {
  return Object.freeze({ anchor, head });
}

function isCaret(selection) {
  return selection.anchor === selection.head;
}

/** The lower offset of the selection. */
function selectionStart(selection) {
  return Math.min(selection.anchor, selection.head);
}

/** The higher offset of the selection. */
function selectionEnd(selection) {
  return Math.max(selection.anchor, selection.head);
}

function sameSelection(a, b) {
  return a.anchor === b.anchor && a.head === b.head;
}

/**
 * @param {unknown} selection
 * @param {number} length The length of the text.
 * @throws {RangeError} when the selection is not two integer offsets within the text.
 */
function checkSelection(selection, length) {
  const ok = selection
    && [selection.anchor, selection.head].every((offset) => Number.isInteger(offset) && offset >= 0 && offset <= length);
  if (!ok) throw new RangeError(`selection ${JSON.stringify(selection)} is outside a text of length ${length}`);
}

function mapOffset(offset, event) {
  switch (event.type) {
    case 'insert':
      return offset >= event.at ? offset + event.text.length : offset;
    case 'delete':
      if (offset <= event.from) return offset;
      if (offset >= event.to) return offset - (event.to - event.from);
      return event.from;
    default:
      return offset;
  }
}

/**
 * Where a selection is after `event`. An insertion moves the offsets at or after its point right
 * by its length; a deletion moves the offsets after it left, and the offsets inside it to its
 * start. A title change moves nothing.
 *
 * @param {Selection} selection
 * @param {import('./events').DocEvent} event
 * @returns {Selection}
 */
function mapSelection(selection, event) {
  return makeSelection(mapOffset(selection.anchor, event), mapOffset(selection.head, event));
}

module.exports = {
  makeSelection,
  isCaret,
  selectionStart,
  selectionEnd,
  sameSelection,
  checkSelection,
  mapSelection,
};
