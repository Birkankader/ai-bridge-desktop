import { afterEach, describe, expect, it } from 'vitest';
import { escapeIsOwnedElsewhere } from '../escapeOwner';

afterEach(() => { document.body.innerHTML = ''; });

describe('escapeIsOwnedElsewhere', () => {
  it('leaves Escape to the composer when nothing else is open', () => {
    document.body.innerHTML = '<main><div id="composer"></div></main>';
    expect(escapeIsOwnedElsewhere()).toBe(false);
  });

  it('yields to a dialog, a modal and an escape layer', () => {
    for (const html of ['<div role="dialog"></div>', '<div aria-modal="true"></div>', '<div data-escape-layer></div>']) {
      document.body.innerHTML = html;
      expect(escapeIsOwnedElsewhere()).toBe(true);
    }
  });

  it('yields to a question waiting in the stream, which denies the request and ends the turn itself', () => {
    document.body.innerHTML = '<div data-chat-scroll><div data-prompt-dock><section>Run this command?</section></div></div><div id="composer"></div>';
    expect(escapeIsOwnedElsewhere()).toBe(true);
  });
});
