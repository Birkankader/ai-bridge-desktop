import { act, fireEvent, render, renderHook, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { isWindowsClient, MOTION_KEY, readPlayAnyway, roomMotion, useRoomMotion, writePlayAnyway, type RoomMotion } from '../motion';
import { MotionNote } from '../MotionNote';

describe('roomMotion', () => {
  const base = { reduced: false, lowResource: false, playAnyway: false, windows: true };

  it('moves when nothing asks it to stand still', () => {
    expect(roomMotion(base)).toEqual({ still: false, reason: null, playAnyway: false });
    // Play anyway changes nothing then.
    expect(roomMotion({ ...base, playAnyway: true })).toEqual({ still: false, reason: null, playAnyway: true });
  });

  it('stands still with reduced motion, naming Windows animation effects on Windows', () => {
    expect(roomMotion({ ...base, reduced: true })).toEqual({ still: true, reason: 'windowsAnimations', playAnyway: false });
    expect(roomMotion({ ...base, reduced: true, windows: false })).toEqual({ still: true, reason: 'reducedMotion', playAnyway: false });
  });

  it('stands still in low-resource mode, which it names before reduced motion', () => {
    expect(roomMotion({ ...base, lowResource: true })).toEqual({ still: true, reason: 'lowResource', playAnyway: false });
    expect(roomMotion({ ...base, lowResource: true, reduced: true }).reason).toBe('lowResource');
  });

  it('moves anyway when Play anyway was chosen, and still says why it would not', () => {
    expect(roomMotion({ ...base, reduced: true, playAnyway: true })).toEqual({ still: false, reason: 'windowsAnimations', playAnyway: true });
    expect(roomMotion({ ...base, lowResource: true, playAnyway: true })).toEqual({ still: false, reason: 'lowResource', playAnyway: true });
  });
});

describe('Play anyway in localStorage', () => {
  afterEach(() => localStorage.removeItem(MOTION_KEY));

  it('is kept under aibridge:officeMotion as play, and taken away', () => {
    expect(MOTION_KEY).toBe('aibridge:officeMotion');
    expect(readPlayAnyway()).toBe(false);
    writePlayAnyway(true);
    expect(localStorage.getItem('aibridge:officeMotion')).toBe('play');
    expect(readPlayAnyway()).toBe(true);
    writePlayAnyway(false);
    expect(localStorage.getItem('aibridge:officeMotion')).toBeNull();
    expect(readPlayAnyway()).toBe(false);
  });

  it('reads anything else as no', () => {
    localStorage.setItem(MOTION_KEY, 'yes');
    expect(readPlayAnyway()).toBe(false);
  });

  it('survives a storage that refuses', () => {
    const refusing = {
      getItem: () => { throw new Error('denied'); },
      setItem: () => { throw new Error('denied'); },
      removeItem: () => { throw new Error('denied'); },
    };
    expect(readPlayAnyway(refusing)).toBe(false);
    expect(() => writePlayAnyway(true, refusing)).not.toThrow();
    expect(() => writePlayAnyway(false, refusing)).not.toThrow();
  });
});

describe('isWindowsClient', () => {
  it('knows WebView2 on Windows from its user agent', () => {
    expect(isWindowsClient('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0')).toBe(true);
    expect(isWindowsClient('Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)')).toBe(false);
    expect(isWindowsClient('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15')).toBe(false);
  });
});

describe('useRoomMotion', () => {
  afterEach(() => {
    localStorage.removeItem(MOTION_KEY);
    vi.restoreAllMocks();
  });

  function reducedMotion(matches: boolean) {
    vi.spyOn(window, 'matchMedia').mockImplementation(query => ({
      matches: query.includes('prefers-reduced-motion') ? matches : false,
      media: query,
      onchange: null,
      addListener: () => undefined,
      removeListener: () => undefined,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
      dispatchEvent: () => false,
    }) as MediaQueryList);
  }

  it('stands still with reduced motion until Play anyway, which it keeps', () => {
    reducedMotion(true);
    const { result } = renderHook(() => useRoomMotion(false));
    expect(result.current.still).toBe(true);
    expect(result.current.reason).not.toBeNull();
    act(() => result.current.setPlayAnyway(true));
    expect(result.current.still).toBe(false);
    expect(localStorage.getItem(MOTION_KEY)).toBe('play');
    act(() => result.current.setPlayAnyway(false));
    expect(result.current.still).toBe(true);
    expect(localStorage.getItem(MOTION_KEY)).toBeNull();
  });

  it('starts from the choice kept on this computer', () => {
    reducedMotion(false);
    localStorage.setItem(MOTION_KEY, 'play');
    const { result } = renderHook(() => useRoomMotion(true));
    expect(result.current).toMatchObject({ still: false, reason: 'lowResource', playAnyway: true });
  });

  it('follows another window that changes the choice', () => {
    reducedMotion(false);
    const { result } = renderHook(() => useRoomMotion(true));
    expect(result.current.still).toBe(true);
    act(() => {
      localStorage.setItem(MOTION_KEY, 'play');
      window.dispatchEvent(new StorageEvent('storage', { key: MOTION_KEY }));
    });
    expect(result.current.still).toBe(false);
  });
});

describe('MotionNote', () => {
  function note(motion: RoomMotion) {
    const onPlayAnyway = vi.fn();
    const view = render(<MotionNote motion={motion} onPlayAnyway={onPlayAnyway} />);
    return { onPlayAnyway, ...view };
  }

  it('says nothing while nothing asks the room to stand still', () => {
    const { container } = note({ still: false, reason: null, playAnyway: false });
    expect(container).toBeEmptyDOMElement();
  });

  it('says why the room is still, and offers Play anyway', () => {
    const { onPlayAnyway } = note({ still: true, reason: 'windowsAnimations', playAnyway: false });
    expect(screen.getByText('The room is still: animation effects are off in Windows.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Play anyway' }));
    expect(onPlayAnyway).toHaveBeenCalledWith(true);
  });

  it('names low-resource mode and the system setting too', () => {
    note({ still: true, reason: 'lowResource', playAnyway: false });
    expect(screen.getByText('The room is still: low-resource mode is on.')).toBeInTheDocument();
  });

  it('names the reason while playing anyway, and offers Keep still', () => {
    const { onPlayAnyway } = note({ still: false, reason: 'reducedMotion', playAnyway: true });
    expect(screen.getByText('This computer asks for reduced motion; the room moves anyway.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Keep still' }));
    expect(onPlayAnyway).toHaveBeenCalledWith(false);
  });
});
