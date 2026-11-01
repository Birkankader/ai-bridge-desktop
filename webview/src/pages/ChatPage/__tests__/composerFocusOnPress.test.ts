import { afterEach, describe, expect, it } from 'vitest';
import { isPlainTranscriptClick, pressedBottomPanel, pressedControl, pressedPromptDock, pressedTranscript } from '../composerFocusOnPress';

function mount(html: string): HTMLElement {
  document.body.innerHTML = html;
  return document.body;
}

/**
 * Run [check] on a click dispatched from [target], while it is being handled at
 * the page container — the composed path is only filled in during dispatch.
 */
function onPress<T>(target: Element, check: (event: MouseEvent) => T, init: MouseEventInit = {}): T {
  let result: T | undefined;
  const listener = (event: Event) => { result = check(event as MouseEvent); };
  document.body.addEventListener('click', listener);
  target.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0, detail: 1, ...init }));
  document.body.removeEventListener('click', listener);
  return result as T;
}

const collapsed = { isCollapsed: true } as Selection;
const someText = { isCollapsed: false } as Selection;

afterEach(() => { document.body.innerHTML = ''; });

describe('composer focus on press', () => {
  it('tells transcript text apart from the rest of the page', () => {
    mount('<div data-chat-scroll><p id="text">hello</p></div><div id="footer"></div>');
    expect(onPress(document.getElementById('text')!, pressedTranscript)).toBe(true);
    expect(onPress(document.getElementById('footer')!, pressedTranscript)).toBe(false);
  });

  it('treats buttons, links, fields and menu items as controls', () => {
    mount('<button id="b"><span id="inner">x</span></button><a id="a" href="#">l</a><div role="menuitem" id="m">i</div><div contenteditable id="e"></div><p id="p">t</p>');
    for (const id of ['inner', 'a', 'm', 'e']) expect(onPress(document.getElementById(id)!, pressedControl)).toBe(true);
    expect(onPress(document.getElementById('p')!, pressedControl)).toBe(false);
  });

  it('hands focus over only for a plain primary click that left nothing selected', () => {
    mount('<div data-chat-scroll><p id="text">hello</p><button id="b">b</button></div>');
    const text = document.getElementById('text')!;
    const plain = (selection: Selection | null) => (event: MouseEvent) => isPlainTranscriptClick(event, selection);
    expect(onPress(text, plain(collapsed))).toBe(true);
    expect(onPress(text, plain(null))).toBe(true);
    // The end of a drag, or a double-click, selected something.
    expect(onPress(text, plain(someText))).toBe(false);
    expect(onPress(text, plain(collapsed), { detail: 2 })).toBe(false);
    expect(onPress(text, plain(collapsed), { button: 2 })).toBe(false);
    expect(onPress(document.getElementById('b')!, plain(collapsed))).toBe(false);
  });

  it('keeps focus where it is for a click on the blank part of the card of a waiting question', () => {
    mount('<div data-chat-scroll><p id="text">hello</p><div data-prompt-dock><section id="card"><h2 id="heading">Run this command?</h2></section></div></div>');
    expect(onPress(document.getElementById('heading')!, pressedPromptDock)).toBe(true);
    expect(onPress(document.getElementById('text')!, pressedPromptDock)).toBe(false);

    const plain = (event: MouseEvent) => isPlainTranscriptClick(event, collapsed);
    // The card sits inside the transcript, yet a plain click on it must not hand focus to the composer.
    expect(onPress(document.getElementById('card')!, plain)).toBe(false);
    expect(onPress(document.getElementById('text')!, plain)).toBe(true);
  });

  it('leaves the bottom panels their own focus, so a terminal keeps the keyboard', () => {
    mount('<section data-bottom-panel="terminal"><div id="screen"><span id="row">$</span></div></section><p id="outside">t</p>');
    expect(onPress(document.getElementById('screen')!, pressedBottomPanel)).toBe(true);
    expect(onPress(document.getElementById('row')!, pressedBottomPanel)).toBe(true);
    expect(onPress(document.getElementById('outside')!, pressedBottomPanel)).toBe(false);
  });
});
