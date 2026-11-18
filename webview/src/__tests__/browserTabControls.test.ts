import { afterEach, expect, it, vi } from 'vitest';
import controlsScript from '../../../desktop/src-tauri/browser-bridge/controls.js?raw';

type Request = { action: string; listId?: string; target?: string; value?: string };
type Result = { controls?: { target: string; role: string; label: string }[]; filled?: boolean; clicked?: boolean };
const page = window as Window & { aiBridgeTab?: (request: Request) => Result };

afterEach(() => {
  delete page.aiBridgeTab;
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

it('uses observed controls, delivers form events, and refuses a replaced or stale target', () => {
  document.body.innerHTML = '<input aria-label="Name"><input type="password"><button aria-label="Save">Save</button>';
  const field = document.querySelector('input')!;
  const button = document.querySelector('button')!;
  let pointed: Element = field;
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 80, 24));
  Object.defineProperty(document, 'elementFromPoint', { configurable: true, value: () => pointed });
  field.scrollIntoView = button.scrollIntoView = vi.fn();
  const onInput = vi.fn(), onChange = vi.fn(), onClick = vi.fn();
  field.addEventListener('input', onInput);
  field.addEventListener('change', onChange);
  button.addEventListener('click', onClick);
  window.eval(controlsScript);
  const run = page.aiBridgeTab!;
  const list = () => run({ action: 'list', listId: crypto.randomUUID() }).controls!;
  const old = list()[0];
  const [name, save] = list();
  expect([name.label, save.label]).toEqual(['Name', 'Save']);
  expect(() => run({action: 'fill', target: old.target, value: 'old'})).toThrow('Stale');
  expect(run({action: 'fill', target: name.target, value: 'sample'}).filled).toBe(true);
  expect(field.value).toBe('sample');
  expect(onInput).toHaveBeenCalledOnce();
  expect(onChange).toHaveBeenCalledOnce();
  expect(() => run({action: 'click', target: save.target})).toThrow('covered');
  pointed = button;
  expect(run({action: 'click', target: save.target}).clicked).toBe(true);
  expect(onClick).toHaveBeenCalledOnce();
  button.replaceWith(button.cloneNode(true));
  expect(() => run({action: 'click', target: save.target})).toThrow('changed');
  expect(list()).toHaveLength(2);
  Reflect.deleteProperty(document, 'elementFromPoint');
});
