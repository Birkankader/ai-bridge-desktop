'use strict';

const todoList = document.querySelector('#todos');

// TODO: debounce the input handler
function onInput(event) {
  todoList.dataset.filter = event.target.value;
}

/* TODO: remove the legacy polyfill below once IE is gone */
if (!Array.prototype.includes) {
  Array.prototype.includes = function (x) { return this.indexOf(x) !== -1; };
}

module.exports = { onInput };
