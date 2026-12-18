'use strict';

/**
 * A document: a title and a plain-text body. Documents are immutable values; every change makes a
 * new one.
 *
 * @typedef {{ readonly title: string, readonly text: string }} Doc
 */

/**
 * @param {string} title
 * @param {string} text
 * @returns {Doc}
 */
function makeDocument(title, text) {
  return Object.freeze({ title, text });
}

/** The document every editor starts from: no title and no text. */
function emptyDocument() {
  return makeDocument('', '');
}

/** Whether two documents have the same title and the same text. */
function sameDocument(a, b) {
  return a.title === b.title && a.text === b.text;
}

module.exports = { makeDocument, emptyDocument, sameDocument };
