'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const {
  createEditor,
  replay,
  typeText,
  paste,
  deleteBackward,
  deleteForward,
  setTitle,
  selectAll,
  insertEvent,
} = require('../src');

test('typing replaces the selection and leaves a caret after the text', () => {
  const editor = createEditor();
  assert.equal(typeText(editor, 'Hello world'), true);
  editor.select(6, 11);
  typeText(editor, 'there');
  assert.equal(editor.text, 'Hello there');
  assert.deepEqual(editor.selection, { anchor: 11, head: 11 });
});

test('backspace and delete', () => {
  const editor = createEditor();
  paste(editor, 'abcdef');
  editor.select(3);
  assert.equal(deleteBackward(editor), true);
  assert.equal(editor.text, 'abdef');
  assert.deepEqual(editor.selection, { anchor: 2, head: 2 });
  assert.equal(deleteForward(editor), true);
  assert.equal(editor.text, 'abef');
  editor.select(4, 1);
  deleteBackward(editor);
  assert.equal(editor.text, 'a');
  assert.deepEqual(editor.selection, { anchor: 1, head: 1 });
  editor.select(0);
  assert.equal(deleteBackward(editor), false);
  editor.select(1);
  assert.equal(deleteForward(editor), false);
});

test('commands that change nothing dispatch nothing', () => {
  const editor = createEditor();
  const kinds = [];
  editor.subscribe(({ kind }) => kinds.push(kind));
  assert.equal(typeText(editor, ''), false);
  assert.equal(setTitle(editor, ''), false);
  assert.equal(setTitle(editor, 'Notes'), true);
  selectAll(editor);
  assert.deepEqual(kinds, ['title', 'select']);
  assert.equal(editor.log.length, 1);
});

test('the log replays to the document', () => {
  let time = 100;
  const editor = createEditor({ now: () => time });
  setTitle(editor, 'Plan');
  typeText(editor, 'one two');
  time = 250;
  editor.select(3, 7);
  deleteBackward(editor);
  assert.deepEqual(replay(editor.log), editor.document);
  assert.equal(editor.updatedAt, 250);
});

test('dispatch maps the selection when none is given and changes nothing on a bad event', () => {
  const editor = createEditor();
  paste(editor, 'world');
  editor.select(0, 5);
  assert.equal(editor.dispatch([insertEvent(0, 'hello ')]), true);
  assert.deepEqual(editor.selection, { anchor: 6, head: 11 });
  assert.throws(() => editor.dispatch([insertEvent(0, 'x'), insertEvent(99, 'y')]), RangeError);
  assert.equal(editor.text, 'hello world');
  assert.equal(editor.log.length, 2);
});
