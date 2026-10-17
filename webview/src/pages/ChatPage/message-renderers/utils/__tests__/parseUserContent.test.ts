import { describe, it, expect } from 'vitest';
import { parseUserContent } from '../parseUserContent';

describe('parseUserContent', () => {
  it('returns plain text without tags unchanged', () => {
    const result = parseUserContent('Hello, world!');
    expect(result.text).toBe('Hello, world!');
    expect(result.contexts).toEqual([]);
  });

  it('extracts the file path from an <ide_opened_file> tag', () => {
    const content = '<ide_opened_file>The user opened the file /Users/test/project/src/App.tsx in the IDE. This may or may not be related to the current task.</ide_opened_file>\nHello there';
    const result = parseUserContent(content);

    expect(result.text).toBe('Hello there');
    expect(result.contexts).toHaveLength(1);
    expect(result.contexts[0]).toMatchObject({
      type: 'file',
      path: '/Users/test/project/src/App.tsx',
    });
  });

  it('extracts the selection info from an <ide_selection> tag', () => {
    const content = '<ide_selection>The user selected the lines 42 to 51 from /Users/test/project/src/App.tsx:\nconst foo = "bar";\nconst baz = 123;\n\nThis may or may not be related to the current task.</ide_selection>\nPlease fix this code';
    const result = parseUserContent(content);

    expect(result.text).toBe('Please fix this code');
    expect(result.contexts).toHaveLength(1);
    expect(result.contexts[0]).toMatchObject({
      type: 'selection',
      path: '/Users/test/project/src/App.tsx',
      startLine: 42,
      endLine: 51,
    });
    expect(result.contexts[0].content).toContain('const foo = "bar"');
  });

  it('handles multiple tags at once', () => {
    const content = '<ide_opened_file>The user opened the file /path/a.ts in the IDE. This may or may not be related to the current task.</ide_opened_file>\n<ide_opened_file>The user opened the file /path/b.ts in the IDE. This may or may not be related to the current task.</ide_opened_file>\nMessage';
    const result = parseUserContent(content);

    expect(result.text).toBe('Message');
    expect(result.contexts).toHaveLength(2);
    expect(result.contexts[0].path).toBe('/path/a.ts');
    expect(result.contexts[1].path).toBe('/path/b.ts');
  });

  it('strips <system-reminder> tags without extracting them as context', () => {
    const content = '<system-reminder>Some system info here</system-reminder>\nHere is my question';
    const result = parseUserContent(content);

    expect(result.text).toBe('Here is my question');
    expect(result.contexts).toEqual([]);
  });

  it('handles a mix of tags', () => {
    const content = '<ide_opened_file>The user opened the file /path/file.ts in the IDE. This may or may not be related to the current task.</ide_opened_file>\n<system-reminder>Reminder text</system-reminder>\nUser message';
    const result = parseUserContent(content);

    expect(result.text).toBe('User message');
    expect(result.contexts).toHaveLength(1);
    expect(result.contexts[0].type).toBe('file');
  });

  it('collapses excess newlines left after removing tags', () => {
    const content = '<ide_opened_file>The user opened the file /path/file.ts in the IDE. This may or may not be related to the current task.</ide_opened_file>\n\n\n\nMessage';
    const result = parseUserContent(content);

    expect(result.text).toBe('Message');
  });

  it('returns an empty string when there are only tags and no user text', () => {
    const content = '<ide_opened_file>The user opened the file /path/file.ts in the IDE. This may or may not be related to the current task.</ide_opened_file>';
    const result = parseUserContent(content);

    expect(result.text).toBe('');
    expect(result.contexts).toHaveLength(1);
  });

  it('sets the flag and keeps the content when local-command-stdout is present', () => {
    const content = '<local-command-stdout>Set model to claude-opus-4-8[1m]</local-command-stdout>';
    const result = parseUserContent(content);

    expect(result.hasLocalCommandStdout).toBe(true);
    expect(result.text).toBe('Set model to claude-opus-4-8[1m]');
  });

  it('leaves the flag false when there is no local-command-stdout', () => {
    const result = parseUserContent('A regular user message');

    expect(result.hasLocalCommandStdout).toBe(false);
  });

  it('lifts out <image-summary> blocks, the text an image went to a text-only model as', () => {
    const summary = '<image-summary file="dialog.png" format="PNG" size="400x200">\nText (Fake OCR):\n- "Save" 1,2 3x4\n</image-summary>';
    const result = parseUserContent(`Move the right button a little\n${summary}`);

    expect(result.text).toBe('Move the right button a little');
    expect(result.imageSummaries).toEqual([{ file: 'dialog.png', text: summary }]);
  });

  it('adds no imageSummaries key when there are none', () => {
    expect(parseUserContent('plain')).not.toHaveProperty('imageSummaries');
  });
});
