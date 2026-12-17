import type {
  TerminalImageSnapshot,
  TerminalStateRequestEvent,
} from '../types';
import type { TerminalScreenCell, TerminalScreenSource } from './screenSnapshot';

const DEFAULT_BG = '#0b0f17';
const DEFAULT_FG = '#e5e7eb';
const CURSOR_COLOR = 'rgba(96, 165, 250, 0.55)';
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

/**
 * Cross-platform visual "eyes" capture: renders the live xterm buffer directly
 * onto an offscreen 2D canvas (preserving ANSI/256/RGB colors, inverse, bold,
 * cursor, and optional 0-based row/column rulers) and encodes a PNG base64.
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
  const metrics = computeTerminalCanvasMetrics(source.cols, source.rows, includeRuler);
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
    ctx.font = `10px JetBrains Mono, ui-monospace, SFMono-Regular, monospace`;
    ctx.fillStyle = RULER_FG;
    for (let col = 0; col < source.cols; col += 10) {
      ctx.fillText(String(col), originX + col * metrics.cellWidth, metrics.padY);
    }
    for (let row = 0; row < source.rows; row += 1) {
      const label = String(row).padStart(2, ' ');
      ctx.fillText(label, metrics.padX, originY + row * metrics.cellHeight + 3);
    }
  }

  const buffer = source.buffer.active;
  for (let row = 0; row < source.rows; row += 1) {
    const line = buffer.getLine(buffer.viewportY + row);
    const fallbackText = line?.translateToString(false) ?? '';
    const y = originY + row * metrics.cellHeight;
    for (let col = 0; col < source.cols; col += 1) {
      const cell = line?.getCell?.(col);
      const ch = cell?.getChars ? cell.getChars() : fallbackText[col] ?? '';
      const width = cell?.getWidth ? cell.getWidth() : 1;
      if (width === 0) continue;

      const style = readCellColors(cell);
      const x = originX + col * metrics.cellWidth;
      if (style.bg !== DEFAULT_BG) {
        ctx.fillStyle = style.bg;
        ctx.fillRect(x, y, metrics.cellWidth * Math.max(1, width), metrics.cellHeight);
      }
      if (ch && ch !== ' ') {
        ctx.save();
        if (style.dim) ctx.globalAlpha = 0.65;
        ctx.font = `${style.bold ? 'bold ' : ''}${metrics.fontSize}px JetBrains Mono, ui-monospace, SFMono-Regular, monospace`;
        ctx.fillStyle = style.fg;
        ctx.fillText(ch, x, y + 2);
        if (style.underline) {
          ctx.fillRect(x, y + metrics.cellHeight - 2, metrics.cellWidth * Math.max(1, width), 1);
        }
        ctx.restore();
      }
    }
  }

  // Draw live cursor block
  if (
    buffer.cursorX >= 0 &&
    buffer.cursorX < source.cols &&
    buffer.cursorY >= 0 &&
    buffer.cursorY < source.rows
  ) {
    ctx.fillStyle = CURSOR_COLOR;
    ctx.fillRect(
      originX + buffer.cursorX * metrics.cellWidth,
      originY + buffer.cursorY * metrics.cellHeight,
      metrics.cellWidth,
      metrics.cellHeight
    );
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
    rows: source.rows,
    cols: source.cols,
    active_buffer: buffer.type,
    mime_type: 'image/png',
    data_base64: dataBase64,
    reason: null,
  };
}
