import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  detectRenderer,
  loadCanvasRenderer,
  type RendererLogLevel,
} from '../../src/terminal/rendererDiagnostics.ts';

function root(selectors: string[]): ParentNode {
  return { querySelector: (s: string) => (selectors.includes(s) ? ({} as Element) : null) } as ParentNode;
}

describe('terminal renderer diagnostics', () => {
  it('reports a failed canvas start instead of dropping it', () => {
    const reports: Array<[RendererLogLevel, string]> = [];
    const ok = loadCanvasRenderer(
      () => {
        throw new Error('WebGL context lost');
      },
      (level, message) => reports.push([level, message])
    );
    assert.equal(ok, false);
    assert.equal(reports.length, 1);
    assert.equal(reports[0][0], 'error');
    assert.match(reports[0][1], /WebGL context lost/);
  });

  it('reports nothing when the canvas renderer loads', () => {
    const reports: string[] = [];
    assert.equal(loadCanvasRenderer(() => {}, (_l, m) => reports.push(m)), true);
    assert.deepEqual(reports, []);
  });

  it('detects canvas, DOM, or unknown renderer from the xterm element', () => {
    assert.equal(detectRenderer(root(['.xterm-screen canvas', '.xterm-rows'])), 'canvas');
    assert.equal(detectRenderer(root(['.xterm-rows'])), 'dom');
    assert.equal(detectRenderer(root([])), 'unknown');
    assert.equal(detectRenderer(null), 'unknown');
  });

  it('TerminalViewport routes canvas loading through the reporting helper', () => {
    const here = dirname(fileURLToPath(import.meta.url));
    const src = readFileSync(resolve(here, '../../src/components/TerminalViewport.tsx'), 'utf8');
    assert.match(src, /loadCanvasRenderer\(/);
    assert.match(src, /detectRenderer\(/);
  });
});
