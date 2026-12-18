HIDDEN = r"""
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {
  createEditor, typeText, paste, deleteBackward, deleteForward, setTitle, serialize, deserialize, replay,
} = require('../src');

function setup(options = {}) {
  const clock = { now: 0 };
  const editor = createEditor({ now: () => clock.now, ...options });
  const typeAt = (time, text) => {
    clock.now = time;
    return typeText(editor, text);
  };
  return { editor, clock, typeAt };
}

const sel = (anchor, head = anchor) => ({ anchor, head });
const selectionOf = (editor) => ({ anchor: editor.selection.anchor, head: editor.selection.head });

function undoAll(editor) {
  const texts = [];
  for (let i = 0; i < 50 && editor.undo(); i++) texts.push(editor.text);
  return texts;
}

test('undo and redo one command, with their return values and canUndo/canRedo', () => {
  const { editor } = setup();
  assert.equal(editor.canUndo, false);
  assert.equal(editor.canRedo, false);
  assert.equal(editor.undo(), false);
  assert.equal(editor.redo(), false);
  paste(editor, 'hello');
  assert.equal(editor.canUndo, true);
  assert.equal(editor.undo(), true);
  assert.equal(editor.text, '');
  assert.deepEqual(selectionOf(editor), sel(0));
  assert.equal(editor.canUndo, false);
  assert.equal(editor.canRedo, true);
  assert.equal(editor.redo(), true);
  assert.equal(editor.text, 'hello');
  assert.deepEqual(selectionOf(editor), sel(5));
  assert.equal(editor.canRedo, false);
  assert.equal(editor.redo(), false);
  assert.equal(editor.text, 'hello');
});

test('steady typing is one step: the gap is measured from the previous typing', () => {
  const { editor, typeAt } = setup();
  typeAt(0, 'a');
  typeAt(900, 'b');
  typeAt(1800, 'c');
  typeAt(2700, 'd');
  assert.equal(editor.text, 'abcd');
  assert.deepEqual(undoAll(editor), ['']);
});

test('a gap of more than groupDelay starts a new step; exactly groupDelay still merges', () => {
  const { editor, typeAt } = setup();
  typeAt(0, 'a');
  typeAt(1000, 'b');
  typeAt(2001, 'c');
  typeAt(2500, 'd');
  assert.deepEqual(undoAll(editor), ['ab', '']);
});

test('groupDelay is an option', () => {
  const { editor, typeAt } = setup({ groupDelay: 50 });
  typeAt(0, 'a');
  typeAt(50, 'b');
  typeAt(101, 'c');
  assert.deepEqual(undoAll(editor), ['ab', '']);
});

test('select closes the typing group, even when it selects the same place', () => {
  const { editor, typeAt } = setup();
  typeAt(0, 'ab');
  editor.select(2);
  typeAt(10, 'c');
  assert.equal(editor.undo(), true);
  assert.equal(editor.text, 'ab');
  assert.deepEqual(selectionOf(editor), sel(2));
  assert.equal(editor.undo(), true);
  assert.equal(editor.text, '');
});

test('other commands close the typing group and are steps of their own', () => {
  const { editor, clock, typeAt } = setup();
  typeAt(0, 'ab');
  clock.now = 10;
  deleteBackward(editor);
  typeAt(20, 'c');
  clock.now = 30;
  paste(editor, 'P');
  typeAt(40, 'd');
  typeAt(50, 'e');
  assert.equal(editor.text, 'acPde');
  assert.deepEqual(undoAll(editor), ['acP', 'ac', 'a', 'ab', '']);
});

test('a command that changes nothing adds no step and does not close the typing group', () => {
  const { editor, clock, typeAt } = setup();
  typeAt(0, 'a');
  clock.now = 5;
  assert.equal(deleteForward(editor), false);
  assert.equal(setTitle(editor, ''), false);
  typeAt(10, 'b');
  assert.deepEqual(undoAll(editor), ['']);
});

test('typing a line break closes the typing group after it', () => {
  const first = setup();
  first.typeAt(0, 'a');
  first.typeAt(10, '\n');
  first.typeAt(20, 'b');
  first.typeAt(30, 'c');
  assert.deepEqual(undoAll(first.editor), ['a\n', '']);

  const second = setup();
  second.typeAt(0, 'x');
  second.typeAt(10, 'y\nz');
  second.typeAt(20, 'w');
  assert.deepEqual(undoAll(second.editor), ['xy\nz', '']);
});

test('undo and redo bring back the selection around a step, direction included', () => {
  const { editor, typeAt } = setup();
  paste(editor, 'hello world');
  editor.select(11, 6);
  typeAt(10, 'there');
  assert.equal(editor.text, 'hello there');
  assert.equal(editor.undo(), true);
  assert.equal(editor.text, 'hello world');
  assert.deepEqual(selectionOf(editor), sel(11, 6));
  assert.equal(editor.redo(), true);
  assert.equal(editor.text, 'hello there');
  assert.deepEqual(selectionOf(editor), sel(11));
});

test('merged typing undoes to before its first typing and redoes to after its last', () => {
  const { editor, typeAt } = setup();
  paste(editor, 'abcdef');
  editor.select(1, 3);
  typeAt(10, 'X');
  typeAt(20, 'Y');
  typeAt(30, 'Z');
  assert.equal(editor.text, 'aXYZdef');
  editor.undo();
  assert.equal(editor.text, 'abcdef');
  assert.deepEqual(selectionOf(editor), sel(1, 3));
  editor.redo();
  assert.equal(editor.text, 'aXYZdef');
  assert.deepEqual(selectionOf(editor), sel(4));
});

test('undoing deletions brings back the text and the selection', () => {
  const { editor } = setup();
  paste(editor, 'hello');
  deleteBackward(editor);
  editor.select(0);
  deleteForward(editor);
  editor.select(3, 1);
  deleteBackward(editor);
  assert.equal(editor.text, 'e');
  const seen = [];
  while (editor.undo()) seen.push([editor.text, selectionOf(editor)]);
  assert.deepEqual(seen, [['ell', sel(3, 1)], ['hell', sel(0)], ['hello', sel(5)], ['', sel(0)]]);
});

test('a title change is a step', () => {
  const { editor, typeAt } = setup();
  setTitle(editor, 'Draft');
  typeAt(0, 'x');
  setTitle(editor, 'Final');
  const back = [];
  while (editor.undo()) back.push([editor.title, editor.text]);
  assert.deepEqual(back, [['Draft', 'x'], ['Draft', ''], ['', '']]);
  while (editor.redo());
  assert.deepEqual([editor.title, editor.text], ['Final', 'x']);
});

test('a new step clears redo; select and commands that change nothing do not', () => {
  const { editor, typeAt } = setup();
  typeAt(0, 'a');
  paste(editor, 'b');
  editor.undo();
  assert.equal(editor.text, 'a');
  editor.select(0);
  assert.equal(deleteBackward(editor), false);
  assert.equal(setTitle(editor, ''), false);
  assert.equal(typeText(editor, ''), false);
  assert.equal(editor.canRedo, true);
  assert.equal(editor.redo(), true);
  assert.equal(editor.text, 'ab');
  editor.undo();
  editor.select(1);
  typeAt(5000, 'c');
  assert.equal(editor.text, 'ac');
  assert.equal(editor.canRedo, false);
  assert.equal(editor.redo(), false);
  assert.equal(editor.text, 'ac');
});

test('typing after undo or redo starts a new step', () => {
  const afterUndo = setup();
  afterUndo.typeAt(0, 'a');
  afterUndo.typeAt(2000, 'b');
  afterUndo.editor.undo();
  afterUndo.typeAt(2005, 'c');
  assert.deepEqual(undoAll(afterUndo.editor), ['a', '']);

  const afterRedo = setup();
  afterRedo.typeAt(0, 'a');
  afterRedo.typeAt(10, 'b');
  afterRedo.editor.undo();
  afterRedo.editor.redo();
  afterRedo.typeAt(20, 'c');
  assert.equal(afterRedo.editor.text, 'abc');
  assert.deepEqual(undoAll(afterRedo.editor), ['ab', '']);
});

test('historyLimit keeps only the newest steps', () => {
  const { editor } = setup({ historyLimit: 3 });
  for (const text of ['a', 'b', 'c', 'd', 'e']) paste(editor, text);
  assert.deepEqual(undoAll(editor), ['abcd', 'abc', 'ab']);
  assert.equal(editor.canUndo, false);
  assert.equal(editor.undo(), false);
  assert.equal(editor.text, 'ab');
  while (editor.redo());
  assert.equal(editor.text, 'abcde');
});

test('the default history limit is 100 steps', () => {
  const { editor } = setup();
  for (let i = 0; i < 101; i++) paste(editor, 'x');
  let undone = 0;
  while (editor.undo()) undone += 1;
  assert.equal(undone, 100);
  assert.equal(editor.text, 'x');
});

test('the log stays append-only and replays to the current document', () => {
  const { editor, clock, typeAt } = setup();
  let previous = editor.log;
  const check = (label) => {
    const log = editor.log;
    assert.deepEqual(log.slice(0, previous.length), previous, `${label}: the log was rewritten`);
    assert.deepEqual(replay(log), editor.document, `${label}: the log does not replay to the document`);
    previous = log;
  };
  setTitle(editor, 'T');
  typeAt(0, 'one');
  editor.select(0, 3);
  typeAt(10, 'two');
  clock.now = 20;
  paste(editor, ' three');
  deleteBackward(editor);
  check('after the commands');
  const before = editor.log.length;
  editor.undo();
  check('after undo');
  assert.ok(editor.log.length > before, 'undo appended nothing to the log');
  editor.undo();
  check('after a second undo');
  editor.redo();
  check('after redo');
  editor.undo();
  editor.undo();
  editor.undo();
  editor.undo();
  check('after undoing everything');
  assert.deepEqual(editor.document, { title: '', text: '' });
  editor.redo();
  editor.redo();
  check('after two redos');
  typeAt(5000, 'new');
  check('after a new step');
});

test('the history survives serialize and deserialize', () => {
  const { editor, clock, typeAt } = setup();
  setTitle(editor, 'Notes');
  typeAt(0, 'Hello');
  typeAt(100, ' world');
  editor.select(6, 11);
  typeAt(200, 'there');
  clock.now = 300;
  paste(editor, '!');
  editor.undo();
  const saved = serialize(editor);
  const data = JSON.parse(saved);
  assert.equal(data.version, 2);
  assert.ok(data.history !== undefined, 'no history in the saved JSON');

  const copy = deserialize(saved, { now: () => clock.now });
  assert.deepEqual([copy.title, copy.text, selectionOf(copy)], ['Notes', 'Hello there', sel(11)]);
  assert.equal(copy.canUndo, true);
  assert.equal(copy.canRedo, true);
  const steps = [['redo', copy.redo()]];
  const states = [[copy.title, copy.text, selectionOf(copy)]];
  for (let i = 0; i < 5; i++) {
    steps.push(['undo', copy.undo()]);
    states.push([copy.title, copy.text, selectionOf(copy)]);
  }
  for (let i = 0; i < 5; i++) {
    steps.push(['redo', copy.redo()]);
    states.push([copy.title, copy.text, selectionOf(copy)]);
  }
  assert.deepEqual(steps.map(([, ok]) => ok), [true, true, true, true, true, false, true, true, true, true, false]);
  assert.deepEqual(states, [
    ['Notes', 'Hello there!', sel(12)],
    ['Notes', 'Hello there', sel(11)],
    ['Notes', 'Hello world', sel(6, 11)],
    ['Notes', '', sel(0)],
    ['', '', sel(0)],
    ['', '', sel(0)],
    ['Notes', '', sel(0)],
    ['Notes', 'Hello world', sel(11)],
    ['Notes', 'Hello there', sel(11)],
    ['Notes', 'Hello there!', sel(12)],
    ['Notes', 'Hello there!', sel(12)],
  ]);
  assert.deepEqual(replay(copy.log), copy.document);
});

test('typing after deserialize starts a new step', () => {
  const { editor, typeAt } = setup();
  typeAt(0, 'a');
  const copy = deserialize(serialize(editor), { now: () => 10 });
  typeText(copy, 'b');
  assert.equal(copy.text, 'ab');
  assert.deepEqual(undoAll(copy), ['a', '']);
});

test('deserialize reads format version 1, which has no history', () => {
  const saved = JSON.stringify({
    version: 1,
    log: [{ type: 'insert', at: 0, text: 'Hello' }],
    selection: { anchor: 5, head: 5 },
    updatedAt: 1,
  });
  const editor = deserialize(saved);
  assert.equal(editor.text, 'Hello');
  assert.equal(editor.canUndo, false);
  assert.equal(editor.undo(), false);
  assert.equal(editor.text, 'Hello');
  paste(editor, '!');
  assert.deepEqual(undoAll(editor), ['Hello']);
});

test('deserialize forgets the oldest steps beyond its historyLimit', () => {
  const { editor } = setup();
  for (const text of ['a', 'b', 'c', 'd', 'e']) paste(editor, text);
  const copy = deserialize(serialize(editor), { historyLimit: 2 });
  assert.deepEqual(undoAll(copy), ['abcd', 'abc']);
  assert.equal(copy.text, 'abc');
});
"""


def verify(ctx):
    ctx.check(ctx.tests_kept("test/model.test.js", "test/editor.test.js", "test/serializer.test.js"),
              "existing tests were changed or removed")
    ctx.write("test/hidden.test.js", HIDDEN)
    ctx.passes(["node", "--test"], timeout=120)
