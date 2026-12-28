import type {
  TerminalImageSnapshot,
  TerminalStateRequestEvent,
} from '../types';
import {
  resolveScreenRegion,
  type TerminalScreenCell,
  type TerminalScreenSource,
} from './screenSnapshot';

const DEFAULT_BG = '#0b0f17';
const DEFAULT_FG = '#e5e7eb';
const CURSOR_COLOR = 'rgba(96, 165, 250, 0.22)';
const CURSOR_BORDER_COLOR = 'rgba(96, 165, 250, 0.85)';
const RULER_BG = '#111827';
const RULER_FG = '#6b7280';

// Standard 16-color xterm ANSI palette tuned for dark theme legibility.
const ANSI_16: readonly string[] = [
  '#111827', // 0 black
  '#ef4444', // 1 red
  '#22c55e', // 2 green
  '#eab308', // 3 yellow
  '#3b82f6', // 4 blue
  '#a855f7', // 5 magenta
  '#06b6d4', // 6 cyan
  '#e5e7eb', // 7 white
  '#6b7280', // 8 bright black
  '#f87171', // 9 bright red
  '#4ade80', // 10 bright green
  '#facc15', // 11 bright yellow
  '#60a5fa', // 12 bright blue
  '#c084fc', // 13 bright magenta
  '#22d3ee', // 14 bright cyan
  '#ffffff', // 15 bright white
];

export function ansi256ToHex(index: number): string {
  if (index < 0 || index > 255) return DEFAULT_FG;
  if (index < 16) return ANSI_16[index];
  if (index >= 232) {
    const shade = 8 + (index - 232) * 10;
    const hex = shade.toString(16).padStart(2, '0');
    return `#${hex}${hex}${hex}`;
  }
  const offset = index - 16;
  const r = Math.floor(offset / 36);
  const g = Math.floor((offset % 36) / 6);
  const b = offset % 6;
  const channel = (v: number) => (v === 0 ? 0 : 55 + v * 40).toString(16).padStart(2, '0');
  return `#${channel(r)}${channel(g)}${channel(b)}`;
}

export function resolveCellColorHex(
  color: number,
  isDefault: boolean,
  isRgb: boolean,
  fallback: string
): string {
  if (isDefault) return fallback;
  if (isRgb) {
    const r = ((color >> 16) & 0xff).toString(16).padStart(2, '0');
    const g = ((color >> 8) & 0xff).toString(16).padStart(2, '0');
    const b = (color & 0xff).toString(16).padStart(2, '0');
    return `#${r}${g}${b}`;
  }
  return ansi256ToHex(color);
}

export interface TerminalCanvasMetrics {
  cellWidth: number;
  cellHeight: number;
  fontSize: number;
  padX: number;
  padY: number;
  gutterLeft: number;
  gutterTop: number;
  width: number;
  height: number;
}

export function computeTerminalCanvasMetrics(
  cols: number,
  rows: number,
  includeRuler: boolean
): TerminalCanvasMetrics {
  const maxWidth = 2400;
  const maxHeight = 1800;
  const safeCols = Math.max(1, cols);
  const safeRows = Math.max(1, rows);
  const padX = 10;
  const padY = 8;
  const gutterLeft = includeRuler ? 34 : 0;
  const gutterTop = includeRuler ? 20 : 0;

  const baseCellWidth = 8;
  const baseCellHeight = 18;
  const baseFontSize = 13;

  const availWidth = Math.max(64, maxWidth - padX * 2 - gutterLeft);
  const availHeight = Math.max(64, maxHeight - padY * 2 - gutterTop);
  const scaleX = availWidth / (safeCols * baseCellWidth);
  const scaleY = availHeight / (safeRows * baseCellHeight);
  const scale = Math.min(1, scaleX, scaleY);

  const cellWidth = Math.max(1, Math.floor(baseCellWidth * scale * 100) / 100);
  const cellHeight = Math.max(2, Math.floor(baseCellHeight * scale * 100) / 100);
  const fontSize = Math.max(6, Math.round(baseFontSize * scale));
  const width = Math.min(
    maxWidth,
    Math.ceil(padX * 2 + gutterLeft + safeCols * cellWidth)
  );
  const height = Math.min(
    maxHeight,
    Math.ceil(padY * 2 + gutterTop + safeRows * cellHeight)
  );
  return {
    cellWidth,
    cellHeight,
    fontSize,
    padX,
    padY,
    gutterLeft,
    gutterTop,
    width,
    height,
  };
}

function readCellColors(cell: TerminalScreenCell | undefined) {
  if (!cell) {
    return { fg: DEFAULT_FG, bg: DEFAULT_BG, bold: false, underline: false, dim: false };
  }
  const rawFg = resolveCellColorHex(
    cell.getFgColor(),
    cell.isFgDefault(),
    Boolean(cell.isFgRGB?.()),
    DEFAULT_FG
  );
  const rawBg = resolveCellColorHex(
    cell.getBgColor?.() ?? 0,
    cell.isBgDefault ? cell.isBgDefault() : true,
    Boolean(cell.isBgRGB?.()),
    DEFAULT_BG
  );
  const inverse = Boolean(cell.isInverse?.());
  return {
    fg: inverse ? rawBg : rawFg,
    bg: inverse ? rawFg : rawBg,
    bold: Boolean(cell.isBold?.()),
    underline: Boolean(cell.isUnderline?.()),
    dim: Boolean(cell.isDim?.()),
  };
}

// Bitmask for Unicode quadrant block elements U+2596–U+259F:
// bit 0 = UL, bit 1 = UR, bit 2 = LL, bit 3 = LR.
const QUADRANT_MASKS: readonly number[] = [
  0b0100, // 0x2596 ▖ LL
  0b1000, // 0x2597 ▗ LR
  0b0001, // 0x2598 ▘ UL
  0b1101, // 0x2599 ▙ UL+LL+LR
  0b1001, // 0x259A ▚ UL+LR
  0b0111, // 0x259B ▛ UL+UR+LL
  0b1011, // 0x259C ▜ UL+UR+LR
  0b0010, // 0x259D ▝ UR
  0b0110, // 0x259E ▞ UR+LL
  0b1110, // 0x259F ▟ UR+LL+LR
];

/**
 * Draw Unicode Block Elements (U+2580–U+259F) geometrically with exact
 * cell-filling rectangles, matching xterm-addon-canvas `customGlyphs: true`.
 * Returns true if the glyph was drawn geometrically.
 */
export function drawBlockElementGlyph(
  ctx: Pick<CanvasRenderingContext2D, 'save' | 'restore' | 'fillRect' | 'fillStyle' | 'globalAlpha'>,
  ch: string,
  x: number,
  y: number,
  w: number,
  h: number,
  fg: string
): boolean {
  if (ch.length !== 1) return false;
  const cp = ch.charCodeAt(0);
  if (cp < 0x2580 || cp > 0x259f) return false;

  ctx.fillStyle = fg;
  // Snap cell bounds to integer pixels so adjacent block rows/columns never
  // subpixel-bleed into neighbouring cells.
  const x0 = Math.floor(x);
  const y0 = Math.floor(y);
  const x1 = Math.floor(x + w);
  const y1 = Math.floor(y + h);
  const pw = Math.max(1, x1 - x0);
  const ph = Math.max(1, y1 - y0);

  if (cp === 0x2580) {
    // ▀ upper half
    ctx.fillRect(x0, y0, pw, Math.round(ph * 0.5));
  } else if (cp >= 0x2581 && cp <= 0x2587) {
    // ▁..▇ lower 1/8..7/8
    const bh = Math.max(1, Math.round((ph * (cp - 0x2580)) / 8));
    ctx.fillRect(x0, y1 - bh, pw, bh);
  } else if (cp === 0x2588) {
    // █ full block
    ctx.fillRect(x0, y0, pw, ph);
  } else if (cp >= 0x2589 && cp <= 0x258f) {
    // ▉..▏ left 7/8..1/8
    const bw = Math.max(1, Math.round((pw * (8 - (cp - 0x2588))) / 8));
    ctx.fillRect(x0, y0, bw, ph);
  } else if (cp === 0x2590) {
    // ▐ right half
    const lx = x0 + Math.floor(pw * 0.5);
    ctx.fillRect(lx, y0, x1 - lx, ph);
  } else if (cp >= 0x2591 && cp <= 0x2593) {
    // ░▒▓ shades (25%, 50%, 75%)
    const alpha = (cp - 0x2590) * 0.25;
    ctx.save();
    ctx.globalAlpha *= alpha;
    ctx.fillRect(x0, y0, pw, ph);
    ctx.restore();
  } else if (cp === 0x2594) {
    // ▔ upper 1/8
    ctx.fillRect(x0, y0, pw, Math.max(1, Math.round(ph / 8)));
  } else if (cp === 0x2595) {
    // ▕ right 1/8
    const bw = Math.max(1, Math.round(pw / 8));
    ctx.fillRect(x1 - bw, y0, bw, ph);
  } else {
    // 0x2596..0x259F quadrant blocks
    const mask = QUADRANT_MASKS[cp - 0x2596];
    const xm = x0 + Math.floor(pw * 0.5);
    const ym = y0 + Math.floor(ph * 0.5);
    const lw = xm - x0;
    const rw = x1 - xm;
    const th = ym - y0;
    const bh = y1 - ym;
    if (mask & 0b0001) ctx.fillRect(x0, y0, lw, th);
    if (mask & 0b0010) ctx.fillRect(xm, y0, rw, th);
    if (mask & 0b0100) ctx.fillRect(x0, ym, lw, bh);
    if (mask & 0b1000) ctx.fillRect(xm, ym, rw, bh);
  }
  return true;
}

/**
 * Cross-platform visual "eyes" capture: renders the live xterm buffer directly
 * onto an offscreen 2D canvas (preserving ANSI/256/RGB colors, geometric block
 * glyphs, inverse, bold, cursor, optional region cropping, and 0-based
 * row/column rulers) and encodes a PNG base64.
 * Works on macOS, Windows, and Linux with zero OS screenshot permissions.
 */
export function renderTerminalScreenToImage(
  request: TerminalStateRequestEvent,
  source: TerminalScreenSource | null,
  outputTruncated: boolean
): TerminalImageSnapshot {
  const fail = (reason: string): TerminalImageSnapshot => ({
    status: 'unavailable',
    bridge_reached: true,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    width: 0,
    height: 0,
    rows: source?.rows ?? 0,
    cols: source?.cols ?? 0,
    active_buffer: source?.buffer.active.type ?? null,
    mime_type: 'image/png',
    data_base64: null,
    reason,
  });

  if (!source) {
    return fail('The live xterm instance is not available');
  }
  if (outputTruncated) {
    return fail('The xterm instance started after output history had already been truncated');
  }
  if (typeof document === 'undefined' || typeof document.createElement !== 'function') {
    return fail('Canvas rendering is unavailable outside a browser/WebView context');
  }

  const includeRuler = Boolean(request.include_ruler);
  const region = resolveScreenRegion(source.rows, source.cols, request);
  const cropRows = Math.max(1, region.rowEnd - region.rowStart + 1);
  const cropCols = Math.max(1, region.colEnd - region.colStart + 1);
  const metrics = computeTerminalCanvasMetrics(cropCols, cropRows, includeRuler);
  const canvas = document.createElement('canvas');
  canvas.width = metrics.width;
  canvas.height = metrics.height;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    return fail('Could not acquire 2D canvas context for terminal capture');
  }

  ctx.fillStyle = DEFAULT_BG;
  ctx.fillRect(0, 0, metrics.width, metrics.height);
  ctx.textBaseline = 'top';

  const originX = metrics.padX + metrics.gutterLeft;
  const originY = metrics.padY + metrics.gutterTop;

  if (includeRuler) {
    ctx.fillStyle = RULER_BG;
    ctx.fillRect(0, 0, metrics.width, originY - 2);
    ctx.fillRect(0, 0, originX - 2, metrics.height);
    ctx.font = `10px "JetBrains Mono NL", "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace`;
    ctx.fillStyle = RULER_FG;
    for (let c = 0; c < cropCols; c += 10) {
      ctx.fillText(String(region.colStart + c), originX + c * metrics.cellWidth, metrics.padY);
    }
    for (let r = 0; r < cropRows; r += 1) {
      const label = String(region.rowStart + r).padStart(2, ' ');
      ctx.fillText(label, metrics.padX, originY + r * metrics.cellHeight + 3);
    }
  }

  const buffer = source.buffer.active;
  // Draw subtle cursor fill BEFORE cell glyphs so the cursor never hides an
  // underlying glyph or block color; draw a crisp 1px outline afterward.
  const cursorVisible =
    buffer.cursorX >= region.colStart &&
    buffer.cursorX <= region.colEnd &&
    buffer.cursorY >= region.rowStart &&
    buffer.cursorY <= region.rowEnd;
  const cursorX = originX + (buffer.cursorX - region.colStart) * metrics.cellWidth;
  const cursorY = originY + (buffer.cursorY - region.rowStart) * metrics.cellHeight;
  if (cursorVisible) {
    ctx.fillStyle = CURSOR_COLOR;
    ctx.fillRect(
      Math.floor(cursorX),
      Math.floor(cursorY),
      Math.max(1, Math.round(metrics.cellWidth)),
      Math.max(1, Math.round(metrics.cellHeight))
    );
  }

  for (let r = 0; r < cropRows; r += 1) {
    const row = region.rowStart + r;
    const line = buffer.getLine(buffer.viewportY + row);
    const fallbackText = line?.translateToString(false) ?? '';
    const y = originY + r * metrics.cellHeight;
    for (let c = 0; c < cropCols; c += 1) {
      const col = region.colStart + c;
      const cell = line?.getCell?.(col);
      const ch = cell?.getChars ? cell.getChars() : fallbackText[col] ?? '';
      const width = cell?.getWidth ? cell.getWidth() : 1;
      if (width === 0) continue;

      const style = readCellColors(cell);
      const x = originX + c * metrics.cellWidth;
      const drawW = metrics.cellWidth * Math.max(1, width);
      if (style.bg !== DEFAULT_BG) {
        ctx.fillStyle = style.bg;
        ctx.fillRect(x, y, drawW, metrics.cellHeight);
      }
      if (ch && ch !== ' ') {
        ctx.save();
        if (style.dim) ctx.globalAlpha = 0.65;
        if (!drawBlockElementGlyph(ctx, ch, x, y, drawW, metrics.cellHeight, style.fg)) {
          ctx.font = `${style.bold ? 'bold ' : ''}${metrics.fontSize}px "JetBrains Mono NL", "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace`;
          ctx.fillStyle = style.fg;
          ctx.fillText(ch, x, y + 2);
        }
        if (style.underline) {
          ctx.fillStyle = style.fg;
          ctx.fillRect(x, y + metrics.cellHeight - 2, drawW, 1);
        }
        ctx.restore();
      }
    }
  }

  // Draw crisp 1px cursor outline on top without obscuring the cell interior
  if (cursorVisible) {
    ctx.save();
    ctx.strokeStyle = CURSOR_BORDER_COLOR;
    ctx.lineWidth = 1;
    ctx.strokeRect(
      Math.floor(cursorX) + 0.5,
      Math.floor(cursorY) + 0.5,
      Math.max(1, Math.round(metrics.cellWidth) - 1),
      Math.max(1, Math.round(metrics.cellHeight) - 1)
    );
    ctx.restore();
  }

  const dataUrl = canvas.toDataURL('image/png');
  const prefix = 'data:image/png;base64,';
  const dataBase64 = dataUrl.startsWith(prefix) ? dataUrl.slice(prefix.length) : dataUrl;

  return {
    status: 'available',
    bridge_reached: true,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    width: metrics.width,
    height: metrics.height,
    rows: cropRows,
    cols: cropCols,
    active_buffer: buffer.type,
    mime_type: 'image/png',
    data_base64: dataBase64,
    reason: null,
  };
}
