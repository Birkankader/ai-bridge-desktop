import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useEffect, useRef, useState } from 'react';
import { afterEach, describe, expect, it } from 'vitest';
import { useOpenerPress } from '../useOpenerPress';

/** A list that closes on any press outside itself, its own button's included. */
function List({ onClose }: { onClose: () => void }) {
  const ref = useRef<HTMLUListElement>(null);
  useEffect(() => {
    const onPress = (event: MouseEvent) => {
      if (!ref.current?.contains(event.target as Node)) onClose();
    };
    document.addEventListener('mousedown', onPress);
    return () => document.removeEventListener('mousedown', onPress);
  }, [onClose]);
  return <ul ref={ref} />;
}

function Bench() {
  const [open, setOpen] = useState(false);
  const press = useOpenerPress(open, () => setOpen(true));
  return <><button type="button" {...press}>Models</button>{open && <List onClose={() => setOpen(false)} />}</>;
}

const press = () => {
  const button = screen.getByRole('button', { name: 'Models' });
  fireEvent.mouseDown(button);
  fireEvent.click(button);
};

afterEach(cleanup);

describe('useOpenerPress', () => {
  it('opens the list, closes it with the second press and opens it again with the third', () => {
    render(<Bench />);
    for (const lists of [1, 0, 1]) {
      press();
      expect(screen.queryAllByRole('list')).toHaveLength(lists);
    }
  });

  it('opens the list from the keyboard, where a click comes without a press', () => {
    render(<Bench />);
    fireEvent.click(screen.getByRole('button', { name: 'Models' }));
    expect(screen.getByRole('list')).toBeInTheDocument();
  });
});
