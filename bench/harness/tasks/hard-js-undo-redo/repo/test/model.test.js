'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const {
  emptyDocument,
  insertEvent,
  deleteEvent,
  titleEvent,
  reduce,
  replay,
  makeSelection,
  mapSelection,
  checkSelection,
} = require('../src');

test('reduce applies each kind of event', () => {
  let doc = reduce(emptyDocument(), insertEvent(0, 'Hello world'));
  doc = reduce(doc, deleteEvent(5, 11));
  doc = reduce(doc, insertEvent(5, ', you'));
  doc = reduce(doc, titleEvent('Greeting'));
  assert.deepEqual(doc, { title: 'Greeting', text: 'Hello, you' });
});

test('reduce refuses events that do not fit', () => {
  assert.throws(() => reduce(emptyDocument(), insertEvent(1, 'x')), RangeError);
  assert.throws(() => reduce(emptyDocument(), insertEvent(0, '')), TypeError);
  assert.throws(() => reduce(reduce(emptyDocument(), insertEvent(0, 'ab')), deleteEvent(1, 1)), TypeError);
  assert.throws(() => reduce(emptyDocument(), { type: 'move' }), TypeError);
});

test('replay starts from the empty document', () => {
  assert.deepEqual(replay([insertEvent(0, 'abc'), deleteEvent(0, 1), titleEvent('t')]), { title: 't', text: 'bc' });
  assert.deepEqual(replay([]), emptyDocument());
});

test('mapSelection moves offsets through insertions and deletions', () => {
  assert.deepEqual(mapSelection(makeSelection(2, 5), insertEvent(2, 'xy')), { anchor: 4, head: 7 });
  assert.deepEqual(mapSelection(makeSelection(2, 5), insertEvent(6, 'xy')), { anchor: 2, head: 5 });
  assert.deepEqual(mapSelection(makeSelection(8, 1), deleteEvent(3, 6)), { anchor: 5, head: 1 });
  assert.deepEqual(mapSelection(makeSelection(4), deleteEvent(3, 6)), { anchor: 3, head: 3 });
  assert.deepEqual(mapSelection(makeSelection(4), titleEvent('x')), { anchor: 4, head: 4 });
});

test('checkSelection refuses offsets outside the text', () => {
  assert.throws(() => checkSelection(makeSelection(0, 4), 3), RangeError);
  assert.throws(() => checkSelection(makeSelection(-1), 3), RangeError);
  assert.doesNotThrow(() => checkSelection(makeSelection(3, 0), 3));
});
