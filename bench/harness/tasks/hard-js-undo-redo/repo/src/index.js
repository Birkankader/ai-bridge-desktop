'use strict';

const { makeDocument, emptyDocument, sameDocument } = require('./document');
const { insertEvent, deleteEvent, titleEvent, checkEvent } = require('./events');
const { reduce, replay } = require('./reducer');
const selection = require('./selection');
const { Editor, createEditor } = require('./editor');
const commands = require('./commands');
const { serialize, deserialize } = require('./serializer');

module.exports = {
  makeDocument,
  emptyDocument,
  sameDocument,
  insertEvent,
  deleteEvent,
  titleEvent,
  checkEvent,
  reduce,
  replay,
  ...selection,
  Editor,
  createEditor,
  ...commands,
  serialize,
  deserialize,
};
