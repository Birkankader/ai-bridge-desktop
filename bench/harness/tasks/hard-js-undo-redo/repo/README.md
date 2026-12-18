# textlog

An event-sourced model of a plain-text document with a title, for editors. Every change of the
document is an event in an append-only log, the document is what the log replays to, and commands
turn what a user does (typing, pasting, deleting) into events. No dependencies; Node.js 18 or later.

```js
const { createEditor, typeText, serialize, deserialize } = require('textlog');

const editor = createEditor();
typeText(editor, 'Hello');
editor.select(0, 5);
typeText(editor, 'Goodbye'); // replaces the selection
editor.text;                 // 'Goodbye'

const copy = deserialize(serialize(editor));
```

## Concepts

- **Document**: `{ title, text }`, an immutable value (`src/document.js`).
- **Events**: the only way a document changes: `insert`, `delete` and `setTitle`
  (`src/events.js`). `reduce(doc, event)` applies one event; `replay(events)` applies a list to the
  empty document (`src/reducer.js`).
- **Selection**: `{ anchor, head }`, two offsets into the text; `anchor === head` is a caret, and a
  head before the anchor is a backward selection (`src/selection.js`). Offsets count UTF-16 code
  units.
- **Editor**: holds the document, the selection and the log (`src/editor.js`). The log is
  append-only: replaying `editor.log` from the empty document always gives `editor.document`. Every
  change of the document goes through `editor.dispatch`.
- **Commands**: functions that take an editor and do what a user does (`src/commands.js`).
- **Serializer**: saves an editor as JSON and loads it back (`src/serializer.js`).

## API

### `createEditor(options)`

| Option | Default | Meaning |
|---|---|---|
| `now` | `Date.now` | The clock, in milliseconds |
| `log` | `[]` | Events to start from; the document is what they replay to |
| `selection` | a caret at 0 | The selection to start with |

### The editor

| Member | Meaning |
|---|---|
| `editor.document`, `editor.text`, `editor.title` | The current document |
| `editor.selection` | The current selection |
| `editor.log` | A copy of the log, oldest event first |
| `editor.updatedAt` | The clock's time of the last change of the document, or `null` |
| `editor.select(anchor, head = anchor)` | Sets the selection; a `RangeError` when an offset is outside the text |
| `editor.dispatch(events, { selection, kind })` | Applies the events, appends them to the log and sets the selection (by default the current one, mapped through the events). Returns whether the document changed. `kind` says which command made the change: `'type'`, `'paste'`, `'delete'`, `'title'` or `'other'` (the default) |
| `editor.subscribe(listener)` | Calls `listener({ kind, events })` after every `dispatch` and `select` (`kind` `'select'`); returns a function that removes it |

### Commands

| Command | What it does | Selection after |
|---|---|---|
| `typeText(editor, text)` | Replaces the selection with `text`, as a user typing does | A caret after the new text |
| `paste(editor, text)` | The same, for text from the clipboard | A caret after the new text |
| `deleteBackward(editor)` | Deletes the selection, or when it is a caret, the character before it (Backspace) | A caret where the deleted text was |
| `deleteForward(editor)` | Deletes the selection, or when it is a caret, the character after it (Delete) | A caret where the deleted text was |
| `setTitle(editor, title)` | Changes the title | Unchanged |
| `selectAll(editor)` | Selects the whole text, the anchor at its start | The whole text |

The commands that can change the document return whether they did. One that would change nothing
(`deleteBackward` at the start of the text, `typeText` of an empty string with a caret, `setTitle`
with the current title) dispatches nothing.

### `serialize(editor)` and `deserialize(json, options)`

`serialize` returns a JSON string. `deserialize` reads one and returns a new editor made with
`options` (those of `createEditor` other than `log` and `selection`, which come from the file).

The format, version 1:

```json
{
  "version": 1,
  "log": [{ "type": "insert", "at": 0, "text": "Hello" }],
  "selection": { "anchor": 5, "head": 5 },
  "updatedAt": 1700000000000
}
```

The document itself is not stored: it is what `log` replays to. `deserialize` throws an `Error`
for a format version it does not read.

## Undo and redo

> This section specifies the editor's history. It is not implemented yet.

The editor keeps a history of the changes of its document, so they can be undone and redone.

### API

- `editor.undo()` reverts the latest step that has not been undone, and `editor.redo()` applies
  again the latest step that was undone. Each returns `true` when it did so, and `false`, changing
  nothing, when there is nothing to undo or redo.
- `editor.canUndo` and `editor.canRedo` are read-only properties: whether `undo()` or `redo()`
  would do something.
- `createEditor` (and so `deserialize`) takes two more options: `groupDelay`, 1000 by default, and
  `historyLimit`, 100 by default (below).

### Steps

1. Every change of the document through `dispatch`, and so every command that changes the
   document, adds one *step* to the history, except typing that is merged into the step before it
   (below). Calling `select` is never a step.
2. A command that does not change the document adds no step and leaves the history as it was; in
   particular the steps that could be redone stay.
3. A new step removes every step that could be redone.

### Grouping of typing

A `typeText` call is merged into the latest step, instead of adding one, when both hold:

1. the latest step was made by `typeText`, and the editor's typing group is still open;
2. the call comes at most `groupDelay` milliseconds after the previous `typeText` of that step,
   measured with the editor's `now()`. The gap is measured from the previous typing, not from the
   first one of the step, so steady typing stays one step; a gap of exactly `groupDelay` still
   merges.

The typing group is closed by every other change of the document, by every `select` call (also
one that selects what was already selected), by `undo` and `redo`, and by typing text that contains
a line break (`\n`): that typing is merged like any other when it can be, but the next typing
starts a new step. An editor made by `deserialize` starts with the group closed.

### Selection

Undoing a step brings back the document and the selection (anchor and head, so its direction too)
exactly as they were just before the step; for a step of merged typing, before its first typing.
Redoing a step brings back the document and the selection as they were just after it; for merged
typing, after its last typing.

### History limit

At most `historyLimit` steps can be undone. When a new step would make more, the oldest step is
forgotten: it can no longer be undone.

### The log

Undo and redo change the document with events, like every other change: they append to the log,
which stays append-only, and replaying `editor.log` still gives the current document.

### Saving

`serialize` writes format version 2: version 1 plus a `history` field with the steps that can be
undone and redone. The shape of `history` is up to the implementation, as long as it is plain
JSON. An editor made by `deserialize(serialize(editor))` can undo and redo the same steps as
`editor`, with the same documents and selections. `deserialize` still reads version 1, which has no
history. When a saved history has more steps that can be undone than the new editor's
`historyLimit`, the oldest of them are forgotten.

## Development

    npm test

The tests use Node's own test runner; there is nothing to install.
