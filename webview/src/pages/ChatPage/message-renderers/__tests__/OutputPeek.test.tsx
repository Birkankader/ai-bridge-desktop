import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { NativeToolProjection } from '@/types';
import { NativeToolCard } from '../NativeToolCard';
import { OutputPeek, outputPeek } from '../components/OutputPeek';

vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => null }));

afterEach(cleanup);

function command(overrides: Partial<NativeToolProjection>): NativeToolProjection {
  return { toolCallId: 'call-1', name: 'run_command', arguments: { command: 'mvn test' }, status: 'done', ...overrides };
}

describe('outputPeek', () => {
  it('keeps the last lines that say something and counts the ones before', () => {
    expect(outputPeek('one\n\ntwo\nthree\r\n\u001b[32mfour\u001b[0m\n\n')).toEqual({ lines: ['two', 'three', 'four'], earlier: 1 });
    expect(outputPeek(' \n')).toEqual({ lines: [], earlier: 0 });
  });

  it('counts every line of a long output, and cuts a line that never ends', () => {
    const log = Array.from({ length: 3_000 }, (_, at) => `line ${at}`).join('\n');
    expect(outputPeek(log)).toEqual({ lines: ['line 2997', 'line 2998', 'line 2999'], earlier: 2_997 });
    expect(outputPeek('x'.repeat(10_000)).lines[0]).toHaveLength(241);
  });
});

describe('OutputPeek', () => {
  it('says how many lines came before and opens the step on a click', () => {
    const onOpen = vi.fn();
    const { container } = render(<OutputPeek text={'a\nb\nc\nd\ne'} onOpen={onOpen} />);
    expect(screen.getByText('… 2 earlier lines')).toBeInTheDocument();
    fireEvent.click(container.querySelector('[data-output-peek]')!);
    expect(onOpen).toHaveBeenCalledOnce();
  });
});

describe('a command of the built-in agent', () => {
  it('shows how it ended under its closed line, and the whole output instead once open', () => {
    const { container } = render(<NativeToolCard tool={command({ result: { stdout: 'Compiling\nBUILD SUCCESS\n', stderr: '', exitCode: 0 } })} />);
    const peek = container.querySelector('[data-output-peek]')!;
    expect(peek).toHaveTextContent('BUILD SUCCESS');
    fireEvent.click(peek);
    expect(container.querySelector('[data-output-peek]')).toBeNull();
    expect(container.querySelector('[data-native-output]')).toHaveTextContent('Compiling');
  });

  it('shows the error stream when nothing else was printed, and nothing for a silent command', () => {
    const warned = render(<NativeToolCard tool={command({ result: { stdout: '', stderr: 'deprecated\n', exitCode: 0 } })} />);
    expect(warned.container.querySelector('[data-output-peek]')).toHaveTextContent('deprecated');
    cleanup();
    const silent = render(<NativeToolCard tool={command({ result: { stdout: '', stderr: '', exitCode: 0 } })} />);
    expect(silent.container.querySelector('[data-output-peek]')).toBeNull();
  });
});
