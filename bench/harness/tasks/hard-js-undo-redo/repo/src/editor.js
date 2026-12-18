'use strict';

const { emptyDocument, sameDocument } = require('./document');
const { reduce } = require('./reducer');
const { makeSelection, checkSelection, mapSelection } = require('./selection');

/**
 * An editor holds one document, its selection and the log of every event applied to it.
 *
 * The log is append-only: replaying it from the empty document always gives the current document.
 * Every change of the document goes through {@link Editor#dispatch}.
 */
class Editor {
  /**
   * @param {object} [options]
   * @param {() => number} [options.now] The clock, in milliseconds (default `Date.now`).
   * @param {import('./events').DocEvent[]} [options.log] Events to start from; the document is what
   *   they replay to.
   * @param {import('./selection').Selection} [options.selection] The selection to start with
   *   (default: a caret at 0).
   */
  constructor({ now = Date.now, log = [], selection } = {}) {
    if (typeof now !== 'function') throw new TypeError('now must be a function');
    this._now = now;
    this._doc = emptyDocument();
    this._log = [];
    for (const event of log) {
      this._doc = reduce(this._doc, event);
      this._log.push(Object.freeze({ ...event }));
    }
    const initial = selection || makeSelection(0);
    checkSelection(initial, this._doc.text.length);
    this._selection = makeSelection(initial.anchor, initial.head);
    this._listeners = new Set();
    /** The clock's time of the last change of the document, or null. */
    this.updatedAt = null;
  }

  /** The current document. */
  get document() {
    return this._doc;
  }

  get text() {
    return this._doc.text;
  }

  get title() {
    return this._doc.title;
  }

  /** The current selection. */
  get selection() {
    return this._selection;
  }

  /** A copy of the log: every event applied to the document, oldest first. */
  get log() {
    return this._log.slice();
  }

  /**
   * Set the selection. Does not change the document.
   * @param {number} anchor
   * @param {number} [head] Defaults to `anchor` (a caret).
   * @throws {RangeError} when an offset is outside the text.
   */
  select(anchor, head = anchor) {
    const next = makeSelection(anchor, head);
    checkSelection(next, this._doc.text.length);
    this._selection = next;
    this._notify({ kind: 'select', events: [] });
  }

  /**
   * Apply `events` in order, append them to the log and set the selection. Nothing changes when one
   * of the events does not fit.
   *
   * @param {import('./events').DocEvent[]} events
   * @param {object} [options]
   * @param {import('./selection').Selection} [options.selection] The selection after the change
   *   (default: the current selection mapped through the events).
   * @param {string} [options.kind] Which command made the change, for listeners: `'type'`,
   *   `'paste'`, `'delete'`, `'title'`, or `'other'` (the default).
   * @returns {boolean} Whether the document changed.
   */
  dispatch(events, { selection, kind = 'other' } = {}) {
    let doc = this._doc;
    let next = this._selection;
    for (const event of events) {
      doc = reduce(doc, event);
      next = mapSelection(next, event);
    }
    if (selection) {
      checkSelection(selection, doc.text.length);
      next = makeSelection(selection.anchor, selection.head);
    }
    const changed = !sameDocument(doc, this._doc);
    for (const event of events) this._log.push(Object.freeze({ ...event }));
    this._doc = doc;
    this._selection = next;
    if (changed) this.updatedAt = this._now();
    this._notify({ kind, events: events.slice() });
    return changed;
  }

  /**
   * Call `listener({ kind, events })` after every `dispatch` and every `select`.
   * @param {(change: { kind: string, events: import('./events').DocEvent[] }) => void} listener
   * @returns {() => void} A function that removes the listener.
   */
  subscribe(listener) {
    this._listeners.add(listener);
    return () => this._listeners.delete(listener);
  }

  _notify(change) {
    for (const listener of [...this._listeners]) listener(change);
  }
}

/**
 * @param {ConstructorParameters<typeof Editor>[0]} [options]
 * @returns {Editor}
 */
function createEditor(options) {
  return new Editor(options);
}

module.exports = { Editor, createEditor };
