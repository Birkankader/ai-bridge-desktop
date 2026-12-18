'use strict';

/**
 * Commands: what a user does to a document. Each takes an editor, dispatches the events of the
 * change with the selection after it, and returns whether the document changed. A command that
 * would change nothing dispatches nothing.
 */

const { insertEvent, deleteEvent, titleEvent } = require('./events');
const { makeSelection, selectionStart, selectionEnd, isCaret } = require('./selection');

function replaceSelection(editor, text, kind) {
  if (typeof text !== 'string') throw new TypeError('text must be a string');
  const from = selectionStart(editor.selection);
  const to = selectionEnd(editor.selection);
  const events = [];
  if (to > from) events.push(deleteEvent(from, to));
  if (text !== '') events.push(insertEvent(from, text));
  if (events.length === 0) return false;
  return editor.dispatch(events, { selection: makeSelection(from + text.length), kind });
}

/**
 * Replace the selection with `text`, as a user typing does. The caret ends after the new text.
 * @param {import('./editor').Editor} editor
 * @param {string} text
 */
function typeText(editor, text) {
  return replaceSelection(editor, text, 'type');
}

/**
 * Replace the selection with pasted `text`. The caret ends after the new text.
 * @param {import('./editor').Editor} editor
 * @param {string} text
 */
function paste(editor, text) {
  return replaceSelection(editor, text, 'paste');
}

function deleteSelectionOr(editor, before) {
  const selection = editor.selection;
  let from = selectionStart(selection);
  let to = selectionEnd(selection);
  if (isCaret(selection)) {
    if (before) from -= 1;
    else to += 1;
  }
  if (from < 0 || to > editor.text.length || from === to) return false;
  return editor.dispatch([deleteEvent(from, to)], { selection: makeSelection(from), kind: 'delete' });
}

/**
 * Delete the selection, or when it is a caret, the character before it (Backspace).
 * @param {import('./editor').Editor} editor
 */
function deleteBackward(editor) {
  return deleteSelectionOr(editor, true);
}

/**
 * Delete the selection, or when it is a caret, the character after it (Delete).
 * @param {import('./editor').Editor} editor
 */
function deleteForward(editor) {
  return deleteSelectionOr(editor, false);
}

/**
 * Change the title. The selection stays.
 * @param {import('./editor').Editor} editor
 * @param {string} title
 */
function setTitle(editor, title) {
  if (typeof title !== 'string') throw new TypeError('title must be a string');
  if (title === editor.title) return false;
  return editor.dispatch([titleEvent(title)], { kind: 'title' });
}

/**
 * Select the whole text, the anchor at its start.
 * @param {import('./editor').Editor} editor
 */
function selectAll(editor) {
  editor.select(0, editor.text.length);
}

module.exports = { typeText, paste, deleteBackward, deleteForward, setTitle, selectAll };
