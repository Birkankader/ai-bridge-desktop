'use strict';

/**
 * The editor's history of steps that can be undone and redone (README.md, "Undo and redo").
 *
 * A step is plain JSON: `kind` (the dispatch kind), `events` (what it applied, in order: redo
 * applies them again), `inverse` (the events that revert it, in the order to apply them), `before`
 * and `after` (the selections around it) and `typedAt` (the clock's time of its latest typing).
 */

const { reduce } = require('./reducer');
const { insertEvent, deleteEvent, titleEvent } = require('./events');

/** The event that reverts `event`, which was applied to `doc`. */
function invert(event, doc) {
  switch (event.type) {
    case 'insert':
      return deleteEvent(event.at, event.at + event.text.length);
    case 'delete':
      return insertEvent(event.from, doc.text.slice(event.from, event.to));
    default:
      return titleEvent(doc.title);
  }
}

/** The events that revert `events` applied in order to `doc`, in the order to apply them. */
function inverseOf(events, doc) {
  const inverse = [];
  let current = doc;
  for (const event of events) {
    inverse.unshift(invert(event, current));
    current = reduce(current, event);
  }
  return inverse;
}

function plainSelection(selection) {
  return { anchor: selection.anchor, head: selection.head };
}

class History {
  /**
   * @param {{ groupDelay?: number, historyLimit?: number }} [options]
   */
  constructor({ groupDelay = 1000, historyLimit = 100 } = {}) {
    if (typeof groupDelay !== 'number' || !(groupDelay >= 0)) throw new RangeError('groupDelay must be a number of at least 0');
    if (!Number.isInteger(historyLimit) || historyLimit < 0) throw new RangeError('historyLimit must be an integer of at least 0');
    this.groupDelay = groupDelay;
    this.limit = historyLimit;
    this.undoStack = [];
    this.redoStack = [];
    this.groupOpen = false;
  }

  /**
   * Record a change of the document: a new step, or typing merged into the latest step.
   * @param {{ kind: string, events: object[], docBefore: object, before: object, after: object, time: number }} change
   */
  record({ kind, events, docBefore, before, after, time }) {
    const inverse = inverseOf(events, docBefore);
    const typing = kind === 'type';
    const last = this.undoStack[this.undoStack.length - 1];
    if (typing && this.groupOpen && last && last.kind === 'type' && time - last.typedAt <= this.groupDelay) {
      last.events.push(...events);
      last.inverse = inverse.concat(last.inverse);
      last.after = plainSelection(after);
      last.typedAt = time;
    } else {
      this.undoStack.push({
        kind,
        events: [...events],
        inverse,
        before: plainSelection(before),
        after: plainSelection(after),
        typedAt: time,
      });
      this.trim();
    }
    this.redoStack = [];
    const lineBreak = events.some((event) => event.type === 'insert' && event.text.includes('\n'));
    this.groupOpen = typing && !lineBreak;
  }

  /** Close the typing group: the next typing starts a new step. */
  close() {
    this.groupOpen = false;
  }

  /** Forget the oldest steps beyond the limit. */
  trim() {
    if (this.undoStack.length > this.limit) this.undoStack.splice(0, this.undoStack.length - this.limit);
  }

  /** The history as plain JSON. */
  toJSON() {
    return { undo: this.undoStack, redo: this.redoStack };
  }

  /** Take the steps of a saved history; the typing group stays closed. */
  restore(saved) {
    if (!saved || !Array.isArray(saved.undo) || !Array.isArray(saved.redo)) throw new TypeError('malformed history');
    const copy = (step) => JSON.parse(JSON.stringify(step));
    this.undoStack = saved.undo.map(copy);
    this.redoStack = saved.redo.map(copy);
    this.groupOpen = false;
    this.trim();
  }
}

module.exports = { History, inverseOf };
