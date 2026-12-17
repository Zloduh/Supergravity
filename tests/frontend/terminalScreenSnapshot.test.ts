import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

const {
  buildTerminalScreenSnapshot,
  buildTerminalSelectionSnapshot,
} = await import('../../src/terminal/screenSnapshot.ts');
const {
  createScreenChangeScheduler,
} = await import('../../src/terminal/screenChangeScheduler.ts');
const {
  ansi256ToHex,
  resolveCellColorHex,
  computeTerminalCanvasMetrics,
} = await import('../../src/terminal/screenImage.ts');

describe('terminal screen snapshots', () => {
  it('reads the active buffer even when the xterm DOM renderer is not open', () => {
    const requestedRows: number[] = [];
    const snapshot = buildTerminalScreenSnapshot(
      {
        request_id: 'request-1',
        conversation_id: 'conversation-a',
        terminal_id: 'terminal-a',
        request_type: 'screen',
        max_chars: 100,
      },
      {
        rows: 3,
        cols: 10,
        buffer: {
          active: {
            viewportY: 7,
            cursorX: 4,
            cursorY: 2,
            type: 'alternate',
            getLine(index) {
              requestedRows.push(index);
              const rows = new Map([
                [7, 'top  '],
                [8, 'row 2'],
              ]);
              const text = rows.get(index);
              return text === undefined
                ? undefined
                : { translateToString: (trimRight?: boolean) => {
                    assert.equal(trimRight, false);
                    return text;
                  } };
            },
          },
        },
        getSelection: () => 'selected text',
      },
      false
    );

    assert.equal(snapshot.status, 'available');
    assert.equal(snapshot.viewport_text, 'top  \nrow 2\n');
    assert.equal(snapshot.active_buffer, 'alternate');
    assert.deepEqual(requestedRows, [7, 8, 9]);
    assert.equal(snapshot.cursor_x, 4);
    assert.equal(snapshot.cursor_y, 2);
    assert.equal(snapshot.selection, 'selected text');
  });

  it('caps snapshots on Unicode character boundaries and rejects truncated history', () => {
    const source = {
      rows: 1,
      cols: 8,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 0,
          type: 'normal',
          getLine: () => ({
            translateToString: () => 'A😀B',
          }),
        },
      },
      getSelection: () => '',
    };
    const request = {
      request_id: 'request-2',
      conversation_id: 'conversation-a',
      terminal_id: 'terminal-a',
      request_type: 'screen' as const,
      max_chars: 2,
    };
    const bounded = buildTerminalScreenSnapshot(request, source, false);
    assert.equal(bounded.viewport_text, 'A😀');
    assert.equal(bounded.truncated, true);

    const unavailable = buildTerminalScreenSnapshot(request, source, true);
    assert.equal(unavailable.status, 'unavailable');
    assert.equal(unavailable.viewport_text, '');
  });

  it('extracts per-line foreground colors when getCell is available', () => {
    const snapshot = buildTerminalScreenSnapshot(
      {
        request_id: 'request-colors',
        conversation_id: 'conversation-a',
        terminal_id: 'terminal-a',
        request_type: 'screen',
        max_chars: 100,
      },
      {
        rows: 2,
        cols: 5,
        buffer: {
          active: {
            viewportY: 0,
            cursorX: 0,
            cursorY: 0,
            type: 'normal',
            getLine(index) {
              if (index === 0) {
                return {
                  translateToString: () => 'hello',
                  getCell(col) {
                    if (col < 5) {
                      return { getFgColor: () => 34, isFgDefault: () => false };
                    }
                    return undefined;
                  },
                };
              }
              return {
                translateToString: () => 'plain',
                getCell: () => ({ getFgColor: () => 0, isFgDefault: () => true }),
              };
            },
          },
        },
        getSelection: () => '',
      },
      false
    );
    assert.equal(snapshot.viewport_colors.length, 2);
    assert.equal(snapshot.viewport_colors[0], '34');
    assert.equal(snapshot.viewport_colors[1], '');
  });

  it('returns the current selection or an empty result without reusing stale text', () => {
    const request = {
      request_id: 'request-3',
      conversation_id: 'conversation-a',
      terminal_id: 'terminal-a',
      request_type: 'selection' as const,
      max_chars: 2,
    };
    const source = {
      rows: 1,
      cols: 8,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 0,
          type: 'normal',
          getLine: () => undefined,
        },
      },
      getSelection: () => 'A😀B',
    };
    const selected = buildTerminalSelectionSnapshot(request, source, false);
    assert.equal(selected.status, 'available');
    assert.equal(selected.bridge_reached, true);
    assert.equal(selected.selection, 'A😀');
    assert.equal(selected.has_selection, true);
    assert.equal(selected.truncated, true);

    const empty = buildTerminalSelectionSnapshot(
      request,
      { ...source, getSelection: () => '' },
      false
    );
    assert.equal(empty.status, 'available');
    assert.equal(empty.bridge_reached, true);
    assert.equal(empty.selection, '');
    assert.equal(empty.has_selection, false);

    const unavailable = buildTerminalSelectionSnapshot(request, null, false);
    assert.equal(unavailable.status, 'unavailable');
    assert.equal(unavailable.bridge_reached, false);
    assert.equal(unavailable.selection, null);
    assert.equal(unavailable.has_selection, null);
  });

  it('captures xterm terminal input modes on screen snapshots', () => {
    const snapshot = buildTerminalScreenSnapshot(
      {
        request_id: 'request-modes',
        conversation_id: 'conversation-a',
        terminal_id: 'terminal-a',
        request_type: 'screen',
        max_chars: 100,
      },
      {
        rows: 1,
        cols: 10,
        buffer: {
          active: {
            viewportY: 0,
            cursorX: 0,
            cursorY: 0,
            type: 'alternate',
            getLine: () => ({ translateToString: () => 'curses app' }),
          },
        },
        modes: {
          applicationCursorKeysMode: true,
          applicationKeypadMode: true,
          bracketedPasteMode: true,
          mouseTrackingMode: 'vt200',
        },
        getSelection: () => '',
      },
      false
    );
    assert.deepEqual(snapshot.modes, {
      application_cursor_keys: true,
      application_keypad: true,
      bracketed_paste: true,
      alternate_buffer: true,
      mouse_tracking: 'vt200',
    });
  });
});

describe('screen change scheduler (debounce + maxWait)', () => {
  function createFakeClock() {
    let nowMs = 0;
    let nextId = 1;
    const timers = new Map<number, { at: number; cb: () => void }>();

    const setTimer = (cb: () => void, delayMs: number) => {
      const id = nextId++;
      timers.set(id, { at: nowMs + delayMs, cb });
      return id as unknown as ReturnType<typeof setTimeout>;
    };
    const clearTimer = (handle: ReturnType<typeof setTimeout>) => {
      timers.delete(handle as unknown as number);
    };
    const advanceTo = (targetMs: number) => {
      while (true) {
        let earliestId: number | null = null;
        let earliestAt = Infinity;
        for (const [id, entry] of timers.entries()) {
          if (entry.at <= targetMs && entry.at < earliestAt) {
            earliestAt = entry.at;
            earliestId = id;
          }
        }
        if (earliestId === null) break;
        const entry = timers.get(earliestId)!;
        timers.delete(earliestId);
        nowMs = entry.at;
        entry.cb();
      }
      nowMs = targetMs;
    };

    return { now: () => nowMs, setTimer, clearTimer, advanceTo };
  }

  it('coalesces a short output burst into a single trailing flush', () => {
    const clock = createFakeClock();
    const flushes: number[] = [];
    const scheduler = createScreenChangeScheduler(
      () => flushes.push(clock.now()),
      {
        debounceMs: 150,
        maxWaitMs: 200,
        now: clock.now,
        setTimer: clock.setTimer,
        clearTimer: clock.clearTimer,
      }
    );

    scheduler.schedule();
    clock.advanceTo(10);
    scheduler.schedule();
    clock.advanceTo(20);
    scheduler.schedule();
    clock.advanceTo(500);

    assert.deepEqual(flushes, [170]);
  });

  it('does not starve when a TUI redraws faster than the trailing debounce', () => {
    const clock = createFakeClock();
    const flushes: number[] = [];
    const scheduler = createScreenChangeScheduler(
      () => flushes.push(clock.now()),
      {
        debounceMs: 150,
        maxWaitMs: 200,
        now: clock.now,
        setTimer: clock.setTimer,
        clearTimer: clock.clearTimer,
      }
    );

    // Simulate a 100ms-per-tick TUI (faster than 150ms trailing debounce).
    for (let t = 0; t <= 500; t += 100) {
      clock.advanceTo(t);
      scheduler.schedule();
    }
    clock.advanceTo(800);

    assert.ok(
      flushes.length >= 3,
      `expected periodic flushes under 100ms redraws, got ${JSON.stringify(flushes)}`
    );
    assert.equal(flushes[0], 200);
  });

  it('cancel clears pending timers and resets the maxWait window', () => {
    const clock = createFakeClock();
    const flushes: number[] = [];
    const scheduler = createScreenChangeScheduler(
      () => flushes.push(clock.now()),
      {
        debounceMs: 150,
        maxWaitMs: 200,
        now: clock.now,
        setTimer: clock.setTimer,
        clearTimer: clock.clearTimer,
      }
    );

    scheduler.schedule();
    clock.advanceTo(100);
    scheduler.cancel();
    clock.advanceTo(500);
    assert.deepEqual(flushes, []);
  });
});

describe('compact diff, indexed rows, and canvas image helpers', () => {
  it('computes changed_rows diff when SinceFingerprint matches cache and invalidates on resize or miss', () => {
    const cache = new Map<string, { rows: number; cols: number; lines: string[] }>();
    const lines = ['HEADER   ', 'row 1    ', 'row 2    '];
    const makeSource = (currentLines: string[], cols = 9) => ({
      rows: currentLines.length,
      cols,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 1,
          type: 'normal',
          getLine(idx: number) {
            return { translateToString: () => currentLines[idx] ?? '' };
          },
        },
      },
      getSelection: () => '',
    });

    const first = buildTerminalScreenSnapshot(
      {
        request_id: 'r1',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 1000,
        include_row_numbers: true,
      },
      makeSource(lines),
      false,
      cache
    );
    assert.equal(first.diff_applied, false);
    assert.ok(first.fingerprint);
    assert.equal(first.viewport_text, '00: HEADER\n01: row 1\n02: row 2');

    // Mutate only row 1 and request diff since first.fingerprint.
    const second = buildTerminalScreenSnapshot(
      {
        request_id: 'r2',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 1000,
        since_fingerprint: first.fingerprint,
      },
      makeSource(['HEADER   ', 'row 1 NEW', 'row 2    ']),
      false,
      cache
    );
    assert.equal(second.diff_applied, true);
    assert.deepEqual(second.changed_rows, [{ row: 1, text: 'row 1 NEW' }]);
    assert.equal(second.viewport_text, '01: row 1 NEW');

    // Horizontal-only resize (same rows, new cols) forces full snapshot instead of stale diff.
    const resized = buildTerminalScreenSnapshot(
      {
        request_id: 'r2b',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 1000,
        since_fingerprint: first.fingerprint,
        trim_trailing_spaces: true,
      },
      makeSource(['HEADER      ', 'row 1 NEW   ', 'row 2       '], 12),
      false,
      cache
    );
    assert.equal(resized.diff_applied, false);
    assert.equal(resized.cols, 12);
    assert.deepEqual(resized.changed_rows, []);
    assert.equal(resized.viewport_text, 'HEADER\nrow 1 NEW\nrow 2');

    // Unknown fingerprint falls back honestly to full snapshot.
    const miss = buildTerminalScreenSnapshot(
      {
        request_id: 'r3',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 1000,
        since_fingerprint: 'stale-fp',
        trim_trailing_spaces: true,
      },
      makeSource(['HEADER   ', 'row 1 NEW', 'row 2    ']),
      false,
      cache
    );
    assert.equal(miss.diff_applied, false);
    assert.deepEqual(miss.changed_rows, []);
    assert.equal(miss.viewport_text, 'HEADER\nrow 1 NEW\nrow 2');
  });

  it('decodes ANSI 16/256/RGB colors and scales ultrawide/tall canvas metrics without clipping', () => {
    assert.equal(ansi256ToHex(1), '#ef4444');
    assert.equal(ansi256ToHex(196), '#ff0000');
    assert.equal(ansi256ToHex(232), '#080808');
    assert.equal(resolveCellColorHex(0x112233, false, true, '#000000'), '#112233');
    assert.equal(resolveCellColorHex(1, true, false, '#abcdef'), '#abcdef');

    const noRuler = computeTerminalCanvasMetrics(80, 24, false);
    const withRuler = computeTerminalCanvasMetrics(80, 24, true);
    assert.equal(noRuler.gutterLeft, 0);
    assert.ok(withRuler.width > noRuler.width);
    assert.ok(withRuler.height > noRuler.height);

    // Ultrawide + tall terminal scales cell dimensions so every col and row fits inside 2400x1800.
    const huge = computeTerminalCanvasMetrics(350, 120, true);
    assert.ok(huge.width <= 2400);
    assert.ok(huge.height <= 1800);
    assert.ok(huge.padX * 2 + huge.gutterLeft + 350 * huge.cellWidth <= huge.width + 1);
    assert.ok(huge.padY * 2 + huge.gutterTop + 120 * huge.cellHeight <= huge.height + 1);
  });

  it('detects inverse and distinct-bg TUI selection bars while ignoring uniform canvas backgrounds', () => {
    const rows = [
      'Context: dev  <d> Describe <:> Cmd',
      'NAME         READY  STATUS',
      'web-6c8f     1/1    Running',
      'api-7f9b     1/1    Running',
      'worker-1a2b  1/1    Running',
      ':hpa',
    ];
    // Simulate a dark-themed TUI (all rows share bg=234) where row 3 is selected
    // with a distinct cyan highlight bar (bg=38) and row 5 is an inverse prompt.
    const source = {
      rows: rows.length,
      cols: 40,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 4,
          cursorY: 5,
          type: 'alternate',
          getLine(idx: number) {
            const text = (rows[idx] ?? '').padEnd(40, ' ');
            return {
              translateToString: () => text,
              getCell(col: number) {
                const isSelectedRow = idx === 3;
                const isInverseRow = idx === 5 && col < 4;
                return {
                  getFgColor: () => 7,
                  isFgDefault: () => false,
                  getBgColor: () => (isSelectedRow ? 38 : 234),
                  isBgDefault: () => false,
                  isBgRGB: () => false,
                  isInverse: () => (isInverseRow ? 1 : 0),
                };
              },
            };
          },
        },
      },
      getSelection: () => '',
    };

    const cache = new Map();
    const snap = buildTerminalScreenSnapshot(
      {
        request_id: 'r-k9s',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 16000,
        include_row_numbers: true,
      },
      source,
      false,
      cache
    );

    assert.equal(snap.cursor_line, ':hpa');
    assert.deepEqual(snap.highlighted_rows, [
      { row: 3, text: 'api-7f9b     1/1    Running', style: 'bg' },
      { row: 5, text: ':hpa', style: 'inverse' },
    ]);

    // Subsequent diff frame reports elapsed_ms and omits viewport_colors.
    const snap2 = buildTerminalScreenSnapshot(
      {
        request_id: 'r-k9s-2',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 16000,
        since_fingerprint: snap.fingerprint,
      },
      source,
      false,
      cache
    );
    assert.equal(snap2.diff_applied, true);
    assert.equal(typeof snap2.elapsed_ms, 'number');
    assert.deepEqual(snap2.viewport_colors, []);
  });
});
