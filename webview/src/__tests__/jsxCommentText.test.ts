/**
 * No comment is written as text in JSX.
 *
 * Between JSX elements, `// like this` and a block comment written without braces are not comments:
 * they are text, and React draws them. A `//` comment left between `<Provider>` and the `<div>` under
 * it painted its sentence at the top of the chat in the desktop app, and neither the type checker nor
 * ESLint (this project has no `react/jsx-no-comment-textnodes`) noticed. A comment in JSX has to be
 * a block comment inside braces.
 *
 * Reads every .tsx file with the TypeScript parser and looks at the JSX text nodes themselves, so a
 * `//` inside a string, an attribute (a URL) or a code comment is not mistaken for one.
 */
import { describe, expect, it } from 'vitest';
import ts from 'typescript';

// Every component's source, as text. `?raw` keeps this free of the file system.
const sources = import.meta.glob<string>('../**/*.tsx', { query: '?raw', import: 'default', eager: true });

/** `name:line: text` for each JSX text node in [text] that looks like a comment. */
function commentLikeJsxText(name: string, text: string): string[] {
  const source = ts.createSourceFile(name, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const found: string[] = [];
  const visit = (node: ts.Node) => {
    if (node.kind === ts.SyntaxKind.JsxText) {
      const content = node.getText(source).trim();
      if (content && /\/\/|\/\*|\*\/|<!--/.test(content)) {
        const { line } = source.getLineAndCharacterOfPosition(node.getStart(source));
        found.push(`${name}:${line + 1}: ${content.slice(0, 80)}`);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
}

describe('JSX text', () => {
  it('finds a comment written as text, and leaves a real JSX comment, an expression and a URL alone', () => {
    expect(commentLikeJsxText('probe.tsx', 'export const A = () => (<div>\n  // a comment\n  <b />\n</div>);')).toHaveLength(1);
    expect(commentLikeJsxText('probe.tsx', 'export const A = () => (<div>\n  /* a comment */\n  <b />\n</div>);')).toHaveLength(1);
    expect(commentLikeJsxText(
      'probe.tsx',
      'export const A = () => (<div>{/* a comment */}<b />{"// not text"}<a href="https://example.com/x">link</a></div>);',
    )).toEqual([]);
  });

  it('is never a comment in any component', () => {
    expect(Object.keys(sources).length).toBeGreaterThan(100);
    const offenders = Object.entries(sources).flatMap(([file, text]) => commentLikeJsxText(file, text));
    expect(offenders).toEqual([]);
  });
});
