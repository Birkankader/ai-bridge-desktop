'use strict';

const { makeDocument, emptyDocument } = require('./document');
const { checkEvent } = require('./events');

/**
 * The document after `event`. Pure: `doc` is not changed.
 *
 * @param {import('./document').Doc} doc
 * @param {import('./events').DocEvent} event
 * @returns {import('./document').Doc}
 * @throws {TypeError | RangeError} when the event does not fit the document (see `checkEvent`).
 */
function reduce(doc, event) {
  checkEvent(event, doc);
  switch (event.type) {
    case 'insert':
      return makeDocument(doc.title, doc.text.slice(0, event.at) + event.text + doc.text.slice(event.at));
    case 'delete':
      return makeDocument(doc.title, doc.text.slice(0, event.from) + doc.text.slice(event.to));
    default:
      return makeDocument(event.title, doc.text);
  }
}

/**
 * The document after every event of `events`, in order.
 *
 * @param {Iterable<import('./events').DocEvent>} events
 * @param {import('./document').Doc} [start] The document to start from (default: the empty one).
 * @returns {import('./document').Doc}
 */
function replay(events, start = emptyDocument()) {
  let doc = start;
  for (const event of events) doc = reduce(doc, event);
  return doc;
}

module.exports = { reduce, replay };
