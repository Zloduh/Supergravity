import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { TokenSpeedHistory } from '../../src/components/TokenSpeedHistory.tsx';

describe('TokenSpeedHistory', () => {
  it('shows scaled response bars, the recent maximum, average, and previous-response delta', () => {
    const html = renderToStaticMarkup(
      React.createElement(TokenSpeedHistory, {
        history: [100, 180],
        currentSpeed: 0,
        isStreaming: false,
      })
    );

    assert.match(html, /180\.0/);
    assert.match(html, /↑ \+80\.0 \(80%\)/);
    assert.match(html, /max 180\.0/);
    assert.match(html, /avg 140\.0/);
    assert.match(html, /Oldest/);
    assert.match(html, /Latest/);
    assert.match(html, /Response 2: 180\.0 tok\/s/);
  });

  it('compares live speed to the previous completed response', () => {
    const html = renderToStaticMarkup(
      React.createElement(TokenSpeedHistory, {
        history: [100],
        currentSpeed: 75,
        isStreaming: true,
      })
    );

    assert.match(html, /75\.0/);
    assert.match(html, /↓ -25\.0 \(-25%\)/);
    assert.match(html, /Response 2: 75\.0 tok\/s/);
  });
});
