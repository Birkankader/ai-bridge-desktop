'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { createEditor, typeText, setTitle, serialize, deserialize } = require('../src');

test('an editor survives serialize and deserialize', () => {
  const editor = createEditor({ now: () => 42 });
  setTitle(editor, 'Draft');
  typeText(editor, 'Some text');
  editor.select(5, 0);
  const copy = deserialize(serialize(editor));
  assert.deepEqual(copy.document, editor.document);
  assert.deepEqual(copy.selection, { anchor: 5, head: 0 });
  assert.deepEqual(copy.log, editor.log);
  assert.equal(copy.updatedAt, 42);
});

test('deserialize reads format version 1', () => {
  const saved = JSON.stringify({
    version: 1,
    log: [{ type: 'insert', at: 0, text: 'Hello' }, { type: 'setTitle', title: 'Hi' }],
    selection: { anchor: 5, head: 5 },
    updatedAt: 1700000000000,
  });
  const editor = deserialize(saved);
  assert.equal(editor.text, 'Hello');
  assert.equal(editor.title, 'Hi');
  assert.deepEqual(editor.selection, { anchor: 5, head: 5 });
});

test('deserialize refuses an unknown version', () => {
  assert.throws(() => deserialize(JSON.stringify({ version: 99, log: [] })), /version/);
});
