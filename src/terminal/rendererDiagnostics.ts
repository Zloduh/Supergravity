export type TerminalRenderer = 'canvas' | 'dom' | 'unknown';
export type RendererLogLevel = 'info' | 'error';
export type RendererReporter = (level: RendererLogLevel, message: string) => void;

export function detectRenderer(root: ParentNode | null | undefined): TerminalRenderer {
  if (!root) return 'unknown';
  if (root.querySelector('.xterm-screen canvas')) return 'canvas';
  if (root.querySelector('.xterm-rows')) return 'dom';
  return 'unknown';
}

export function loadCanvasRenderer(load: () => void, report: RendererReporter): boolean {
  try {
    load();
    return true;
  } catch (error) {
    const detail = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
    report('error', `canvas renderer failed to load, falling back to DOM: ${detail}`);
    return false;
  }
}
