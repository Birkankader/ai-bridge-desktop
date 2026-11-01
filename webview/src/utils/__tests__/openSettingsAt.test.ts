import { describe, it, expect, afterEach } from 'vitest';
import { Route } from '@/router';
import {
  openSettingsAt,
  OPEN_SETTINGS_EVENT,
  type OpenSettingsDetail,
} from '../openSettingsAt';

/** Capture the request the utility emits for the app shell to carry out. */
function capture(): { detail: () => OpenSettingsDetail | null; stop: () => void } {
  let captured: OpenSettingsDetail | null = null;
  const handler = (e: Event) => {
    captured = (e as CustomEvent<OpenSettingsDetail>).detail;
  };
  window.addEventListener(OPEN_SETTINGS_EVENT, handler);
  return {
    detail: () => captured,
    stop: () => window.removeEventListener(OPEN_SETTINGS_EVENT, handler),
  };
}

describe('openSettingsAt', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('asks for the page it was given, in this window', async () => {
    const request = capture();

    await openSettingsAt(Route.SETTINGS_ABOUT);

    // The destination must survive the trip — landing on the first page would
    // drop the user somewhere they did not ask for.
    expect(request.detail()).toEqual({ route: Route.SETTINGS_ABOUT });
    request.stop();
  });

  it('works for any settings page, not just the landing one', async () => {
    const request = capture();

    await openSettingsAt(Route.SETTINGS_MODEL, { agent: 'claude' });

    expect(request.detail()).toEqual({ route: Route.SETTINGS_MODEL, agent: 'claude' });
    request.stop();
  });
});
