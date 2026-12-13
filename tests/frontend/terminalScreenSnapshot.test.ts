import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

const {
  buildTerminalScreenSnapshot,
  buildTerminalSelectionSnapshot,
} = await import('../../src/terminal/screenSnapshot.ts');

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
});
