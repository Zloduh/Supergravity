import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const stylesDir = resolve(here, '../../src/styles');
const css = readFileSync(resolve(stylesDir, 'index.css'), 'utf8');
const fontsDir = resolve(stylesDir, 'fonts');

describe('bundled terminal font', () => {
  it('declares @font-face for JetBrains Mono in all four styles', () => {
    for (const [style, weight] of [
      ['normal', 400],
      ['italic', 400],
      ['normal', 700],
      ['italic', 700],
    ] as const) {
      const re = new RegExp(
        `@font-face\\s*{[^}]*font-family:\\s*'JetBrains Mono';[^}]*font-style:\\s*${style};[^}]*font-weight:\\s*${weight};`,
        's'
      );
      assert.ok(re.test(css), `missing @font-face for JetBrains Mono ${style} ${weight}`);
    }
  });

  it('references woff2 files that exist on disk', () => {
    const urls = [...css.matchAll(/url\('\.\/fonts\/([^']+)'\)/g)].map((m) => m[1]);
    assert.ok(urls.length >= 4, 'expected at least four font urls');
    for (const url of urls) {
      assert.ok(
        readFileSync(resolve(fontsDir, url)).length > 1000,
        `font file ${url} missing or truncated`
      );
    }
  });

  it('ships the OFL license next to the fonts', () => {
    const license = readFileSync(resolve(fontsDir, 'OFL-JetBrainsMono.txt'), 'utf8');
    assert.match(license, /SIL Open Font License/i);
  });

  it('terminal viewport font stack resolves to the bundled family first', () => {
    const viewport = readFileSync(
      resolve(here, '../../src/components/TerminalViewport.tsx'),
      'utf8'
    );
    assert.match(
      viewport,
      /fontFamily:\s*'"JetBrains Mono NL", "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace'/
    );
  });

  it('image capture waits for the bundled font before drawing', () => {
    const viewport = readFileSync(
      resolve(here, '../../src/components/TerminalViewport.tsx'),
      'utf8'
    );
    const imageBranch = viewport.indexOf(`request.request_type === 'image'`);
    assert.ok(imageBranch > 0, 'image branch not found');
    const window = viewport.slice(imageBranch, imageBranch + 600);
    assert.match(window, /document\.fonts\.load\('13px "JetBrains Mono"'\)/);
    assert.match(window, /document\.fonts\.load\('bold 13px "JetBrains Mono"'\)/);
  });
});