import { act, fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react';
import { useRef } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const bridge = vi.hoisted(() => ({ isConnected: true, send: vi.fn(), subscribe: vi.fn(() => () => undefined) }));
const toast = vi.hoisted(() => Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('react-hot-toast', () => ({ default: toast }));

import '@/i18n';
import { MessageType } from '@/shared';
import type { OfficeView } from '../officeTypes';
import { roomMenuEntries, type WalkMenu } from '../RoomMenu';
import type { OfficeScene, RoamListener } from '../room/OfficeScene';
import type { RoamState } from '../room/Roaming';
import { useRoam, type Roam } from '../useRoam';
import { promptLines, WalkBar } from '../WalkBar';

const t = (key: string) => key;
const NEAR: RoamState = {
  near: { target: 'item.3', kind: 'sit', menu: null, item: 'seating.sofa', carry: true }, doing: null, carrying: null, ball: null, snow: false, running: false,
};

function hands(state: RoamState | null, more: Partial<Roam> = {}): Roam {
  return {
    state, shared: true, carryAll: true, start: vi.fn(() => true), stop: vi.fn(), use: vi.fn(), carry: vi.fn(), turn: vi.fn(), ball: vi.fn(), emote: vi.fn(), back: vi.fn(), ...more,
  };
}

describe('promptLines', () => {
  it('names the keys of what is in reach', () => {
    expect(promptLines(NEAR, false, t)).toEqual([{ key: 'E', text: 'walk.uses.sit' }, { key: 'G', text: 'walk.carry' }]);
  });

  it('turns a lamp on or off as it is now', () => {
    const lamp: RoamState = { ...NEAR, near: { target: 'item.1', kind: 'switch', menu: null, item: 'lighting.floorlamp', carry: false } };
    expect(promptLines(lamp, false, t)).toEqual([{ key: 'E', text: 'walk.uses.switchOff' }]);
    expect(promptLines(lamp, true, t)).toEqual([{ key: 'E', text: 'walk.uses.switchOn' }]);
  });

  it('says nothing while the hands are full or something is being done', () => {
    expect(promptLines({ ...NEAR, doing: 'sit' }, false, t)).toEqual([]);
    expect(promptLines({ ...NEAR, carrying: { item: 'seating.sofa', fits: true } }, false, t)).toEqual([]);
    expect(promptLines({ ...NEAR, ball: { size: 0.4, onto: false } }, false, t)).toEqual([]);
    expect(promptLines(null, false, t)).toEqual([]);
  });
});

describe('WalkBar', () => {
  it('is not there while the user sits at their desk', () => {
    const { container } = render(<WalkBar roam={hands(null)} off={false} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('uses and carries what is in reach, waves, and goes back to the desk', () => {
    const roam = hands(NEAR);
    render(<WalkBar roam={roam} off={false} />);
    fireEvent.click(screen.getByRole('button', { name: 'Sit down' }));
    fireEvent.click(screen.getByRole('button', { name: 'Carry' }));
    fireEvent.click(screen.getByRole('button', { name: 'Wave' }));
    fireEvent.click(screen.getByRole('button', { name: 'Back to desk' }));
    expect(roam.use).toHaveBeenCalledTimes(1);
    expect(roam.carry).toHaveBeenCalledTimes(1);
    expect(roam.emote).toHaveBeenCalledWith('wave');
    expect(roam.stop).toHaveBeenCalledTimes(1);
  });

  it('gets up from a seat and stops anything else', () => {
    const { rerender } = render(<WalkBar roam={hands({ ...NEAR, doing: 'sit' })} off={false} />);
    expect(screen.getByRole('button', { name: 'Get up' })).toBeInTheDocument();
    rerender(<WalkBar roam={hands({ ...NEAR, doing: 'arcade' })} off={false} />);
    expect(screen.getByRole('button', { name: 'Stop' })).toBeInTheDocument();
  });

  it('rolls a snowball where there is snow, and puts it down or on a snowman', () => {
    const roam = hands({ ...NEAR, snow: true });
    const { rerender } = render(<WalkBar roam={roam} off={false} />);
    fireEvent.click(screen.getByRole('button', { name: 'Snowball' }));
    expect(roam.ball).toHaveBeenCalledTimes(1);
    const pushing = hands({ ...NEAR, near: null, ball: { size: 0.4, onto: false } });
    rerender(<WalkBar roam={pushing} off={false} />);
    expect(screen.getByRole('meter')).toHaveAttribute('aria-valuenow', '40');
    fireEvent.click(screen.getByRole('button', { name: 'Put it down' }));
    expect(pushing.ball).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: 'Let it fall apart' }));
    expect(pushing.back).toHaveBeenCalledTimes(1);
    rerender(<WalkBar roam={hands({ ...NEAR, near: null, ball: { size: 1, onto: true } })} off={false} />);
    expect(screen.getByRole('button', { name: 'Put it on top' })).toBeInTheDocument();
    rerender(<WalkBar roam={hands(NEAR)} off={false} />);
    expect(screen.queryByRole('button', { name: 'Snowball' })).toBeNull();
  });

  it('puts down what is carried only where it has room', () => {
    const roam = hands({ ...NEAR, carrying: { item: 'seating.sofa', fits: false } });
    const { rerender } = render(<WalkBar roam={roam} off={false} />);
    expect(screen.getByRole('button', { name: 'Put down' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Turn it left (Q)' }));
    expect(roam.turn).toHaveBeenCalledWith(1);
    rerender(<WalkBar roam={{ ...roam, state: { ...NEAR, carrying: { item: 'seating.sofa', fits: true } } }} off={false} />);
    fireEvent.click(screen.getByRole('button', { name: 'Put down' }));
    expect(roam.carry).toHaveBeenCalledTimes(1);
  });
});

describe('the menu of a thing', () => {
  const nothing = { onAct: vi.fn(), onMove: vi.fn(), onPutAway: vi.fn(), onDecorate: vi.fn() };
  const sofa = { x: 0, y: 0, target: 'item.3', thing: { id: 3, item: 'seating.sofa', owner: 'can', place: { x: 1, z: 1, turn: 0 } } };
  const menu = (walk: WalkMenu, me = 'me', pick: unknown = sofa) => roomMenuEntries(pick as never, me, 'Can', null, t as never, nothing as never, null, null, null, walk)
    .flatMap(entry => ('label' in entry ? [entry] : []));

  it('offers its use and to carry it, which get the user up', () => {
    const walk: WalkMenu = { blocked: null, carryAll: true, onUse: vi.fn(), onCarry: vi.fn() };
    const entries = menu(walk);
    expect(entries.map(entry => entry.id)).toEqual(expect.arrayContaining(['use.sit', 'carry']));
    entries.find(entry => entry.id === 'use.sit')?.onSelect?.();
    entries.find(entry => entry.id === 'carry')?.onSelect?.();
    expect(walk.onUse).toHaveBeenCalledWith('item.3');
    expect(walk.onCarry).toHaveBeenCalledWith('item.3');
  });

  it('opens a whiteboard people can write on, and has the plough sent out, without getting up', () => {
    const board = { x: 0, y: 0, act: null, target: 'item.12', thing: { id: 12, item: 'furniture.whiteboard', owner: 'can', place: { x: 1, z: 1, turn: 0 } } };
    const walk: WalkMenu = { blocked: null, carryAll: false, onUse: vi.fn(), onCarry: vi.fn(), board: true, onBoard: vi.fn(), plowBy: 'Can', onPlow: vi.fn() };
    const none = { onAct: vi.fn(), onMove: vi.fn(), onPutAway: vi.fn(), onDecorate: vi.fn() };
    const entries = roomMenuEntries(board, 'me', 'Can', null, t, none, null, null, null, walk);
    expect(entries.map(({ id }) => id)).toEqual(['thing', 'board']);
    (entries[1] as { onSelect: () => void }).onSelect();
    expect(walk.onBoard).toHaveBeenCalledWith(12, 'front');
    const behind = roomMenuEntries({ ...board, side: 'back' }, 'me', 'Can', null, t, none, null, null, null, walk);
    (behind[1] as { onSelect: () => void }).onSelect();
    expect(walk.onBoard).toHaveBeenLastCalledWith(12, 'back');
    // With an older server one still walks up to it.
    expect(roomMenuEntries(board, 'me', 'Can', null, t, none, null, null, null, { ...walk, board: false }).map(({ id }) => id)).toEqual(['thing', 'use.write']);
    const plow = roomMenuEntries({ x: 0, y: 0, act: null, target: 'plow', thing: null }, 'me', null, null, t, none, null, null, null, walk);
    expect(plow.map(({ id }) => id)).toEqual(['plow.by', 'plow']);
    (plow[1] as { onSelect: () => void }).onSelect();
    expect(walk.onPlow).toHaveBeenCalledTimes(1);
  });

  it('leaves carrying to the buyer where the office says so, and says why nobody walks', () => {
    const walk: WalkMenu = { blocked: 'still', carryAll: false, onUse: vi.fn(), onCarry: vi.fn() };
    expect(menu(walk).map(entry => entry.id)).not.toContain('carry');
    const own = menu(walk, 'can');
    expect(own.find(entry => entry.id === 'carry')).toMatchObject({ disabled: true, title: 'still' });
  });
});

describe('useRoam', () => {
  const walk = {
    use: vi.fn(), pickUp: vi.fn(), putDown: vi.fn(), turnCarried: vi.fn(), emote: vi.fn(), back: vi.fn(), key: vi.fn(), run: vi.fn(), release: vi.fn(), letGo: vi.fn(),
  };
  let listener: RoamListener | null = null;
  const scene = {
    walk,
    startRoaming: vi.fn((given: RoamListener) => { listener = given; return true; }),
    stopRoaming: vi.fn(() => listener?.end()),
    setCarryAll: vi.fn(),
    setRoamers: vi.fn(),
    roamPose: vi.fn(() => null),
    roamPace: vi.fn(() => 'quiet' as const),
  };
  const place = vi.fn(async () => ({ refused: null }));
  const toggle = vi.fn(async () => ({ refused: 'tooFast' }));
  const view = { roam: { roamers: [], carry: true } } as unknown as OfficeView;

  function open(given: OfficeView | null = view) {
    return renderHook(() => {
      const ref = useRef(scene as unknown as OfficeScene);
      return useRoam({ scene: ref, view: given, me: 'me', connected: true, still: false, place: place as never, toggle: toggle as never });
    });
  }
  const press = (code: string, target: EventTarget = window) => {
    const event = new KeyboardEvent('keydown', { code, key: code, bubbles: true, cancelable: true });
    act(() => { target.dispatchEvent(event); });
    return event;
  };

  beforeEach(() => {
    vi.clearAllMocks();
    listener = null;
    bridge.send.mockResolvedValue({ roamers: [] });
  });

  it('listens to the keys only while the user walks', () => {
    const { result } = open();
    expect(press('KeyW').defaultPrevented).toBe(false);
    act(() => { result.current.start(); });
    expect(result.current.state).not.toBeNull();
    expect(press('KeyW').defaultPrevented).toBe(true);
    press('KeyE');
    press('KeyG');
    press('KeyQ');
    press('Digit2');
    press('ShiftLeft');
    press('Escape');
    expect(walk.key).toHaveBeenCalledWith('KeyW', true);
    expect(walk.use).toHaveBeenCalledTimes(1);
    expect(walk.pickUp).toHaveBeenCalledTimes(1);
    expect(walk.turnCarried).toHaveBeenCalledWith(1);
    expect(walk.emote).toHaveBeenCalledWith('dance');
    expect(walk.run).toHaveBeenCalledWith(true);
    expect(walk.back).toHaveBeenCalledTimes(1);
    act(() => { result.current.stop(); });
    expect(result.current.state).toBeNull();
    expect(press('KeyE').defaultPrevented).toBe(false);
  });

  it('leaves the keys to a field being typed in and to an open menu', () => {
    const { result } = open();
    act(() => { result.current.start(); });
    const { container } = render(<><input aria-label="chat" /><div role="menu" /></>);
    press('KeyE', screen.getByLabelText('chat'));
    press('KeyE');
    expect(walk.use).not.toHaveBeenCalled();
    container.remove();
    press('KeyE');
    expect(walk.use).toHaveBeenCalledTimes(1);
  });

  it('says why a switch was refused, and saves where a thing was put down', async () => {
    const { result } = open();
    act(() => { result.current.start('item.1', true); });
    expect(scene.startRoaming).toHaveBeenCalledWith(expect.anything(), 'item.1', true);
    const at = { x: 1, z: 2, turn: 0 };
    await act(async () => {
      await listener?.put(3, at);
      await listener?.toggle(1, false);
    });
    expect(place).toHaveBeenCalledWith(3, at);
    expect(toggle).toHaveBeenCalledWith(1, false);
    expect(toast.error).toHaveBeenCalledTimes(1);
  });

  it('asks a server that knows walks, and leaves an older one alone', async () => {
    const { result, unmount } = open();
    expect(result.current.shared).toBe(true);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.ROAM_IN_OFFICE, expect.anything(), expect.anything()));
    unmount();
    bridge.send.mockClear();
    const older = open({} as OfficeView);
    expect(older.result.current.shared).toBe(false);
    expect(older.result.current.start()).toBe(true);
    expect(bridge.send).not.toHaveBeenCalled();
  });
});
