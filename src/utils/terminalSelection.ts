export const MAX_TERMINAL_SELECTION_CHARS = 16_000;

export type TerminalDraftWritebackMode = 'replace_draft' | 'append';

export interface TerminalDraftWritebackResult {
  status: 'applied' | 'not_inserted' | 'ambiguous' | 'stale_selection';
  draft: string;
  reason: string | null;
}

function boundedSelection(selection: string) {
  const chars = Array.from(selection);
  const truncated = chars.length > MAX_TERMINAL_SELECTION_CHARS;
  return {
    text: chars.slice(0, MAX_TERMINAL_SELECTION_CHARS).join(''),
    truncated,
  };
}

function inferCodeLanguage(text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return 'text';

  try {
    JSON.parse(trimmed);
    return 'json';
  } catch {
    const lines = trimmed.split(/\r?\n/);
    const isDiff =
      lines.some((line) => line.startsWith('diff --git ')) ||
      (lines.some((line) => line.startsWith('--- ')) &&
        lines.some((line) => line.startsWith('+++ '))) ||
      lines.filter((line) => /^[+-](?![+-])/.test(line)).length >= 2;
    if (isDiff) return 'diff';

    const promptLines = lines.filter((line) =>
      /^\s*(?:\$|#|%|❯)\s+\S/.test(line)
    );
    if (promptLines.length > 0 && promptLines.length * 2 >= lines.length) {
      return 'bash';
    }
    return 'text';
  }
}

function fenceFor(text: string): string {
  const longestFenceRun = Math.max(
    0,
    ...(text.match(/`+/g) ?? []).map((run) => run.length)
  );
  return '`'.repeat(Math.max(3, longestFenceRun + 1));
}

function shellLabel(shell: string): string {
  const clean = shell.replace(/[\r\n]/g, '').trim();
  const basename = clean.split(/[\\/]/).filter(Boolean).pop();
  return basename || 'terminal';
}

function formatBlock(label: string, terminalId: string, shell: string, text: string) {
  const bounded = boundedSelection(text);
  const fence = fenceFor(bounded.text);
  const body = `${bounded.text}${bounded.text.endsWith('\n') ? '' : '\n'}`;
  const truncationNote = bounded.truncated
    ? `\n[Excerpt capped at ${MAX_TERMINAL_SELECTION_CHARS} characters.]`
    : '';
  return `**${label}** — terminal \`${terminalId}\` (\`${shellLabel(shell)}\`)\n\n${fence}${inferCodeLanguage(
    bounded.text
  )}\n${body}${fence}${truncationNote}`;
}

function separatedDraft(draft: string, block: string): string {
  if (!draft) return block;
  const separator = draft.endsWith('\n\n')
    ? ''
    : draft.endsWith('\n')
      ? '\n'
      : '\n\n';
  return `${draft}${separator}${block}`;
}

export function appendTerminalSelectionToDraft(
  draft: string,
  terminalId: string,
  selection: string,
  shell = 'terminal'
): string {
  if (!selection) return draft;
  return separatedDraft(
    draft,
    formatBlock('Terminal selection', terminalId, shell, selection)
  );
}

export interface TerminalScreenContextPayload {
  terminalId: string;
  shell: string;
  rows: number;
  cols: number;
  activeBuffer: string;
  applicationCursorKeys?: boolean;
  selection?: string;
  viewportText: string;
}

/**
 * Formats a compact, structured live terminal context block (selection + trimmed
 * active screen + buffer/mode metadata) and appends it to the unsent chat draft
 * for effortless human-to-agent handoff (`Ask Agent` button or Cmd/Ctrl+Shift+L).
 */
export function appendTerminalScreenContextToDraft(
  draft: string,
  context: TerminalScreenContextPayload
): string {
  const trimmedLines = context.viewportText
    .split('\n')
    .map((line) => line.replace(/\s+$/, ''));
  while (trimmedLines.length > 0 && trimmedLines[trimmedLines.length - 1] === '') {
    trimmedLines.pop();
  }
  const cleanViewport = trimmedLines.join('\n');
  if (!cleanViewport && !context.selection) return draft;

  const metaParts = [
    `terminal \`${context.terminalId}\``,
    `\`${shellLabel(context.shell)}\``,
    `${context.cols}x${context.rows}`,
    `buffer: \`${context.activeBuffer}\``,
  ];
  if (context.applicationCursorKeys) {
    metaParts.push('DECCKM');
  }

  const sections: string[] = [`**Terminal screen context** — ${metaParts.join(' · ')}`];
  if (context.selection) {
    const boundedSel = boundedSelection(context.selection);
    const selFence = fenceFor(boundedSel.text);
    const selBody = `${boundedSel.text}${boundedSel.text.endsWith('\n') ? '' : '\n'}`;
    sections.push(
      `Selected text:\n${selFence}${inferCodeLanguage(boundedSel.text)}\n${selBody}${selFence}`
    );
  }
  if (cleanViewport) {
    const boundedScreen = boundedSelection(cleanViewport);
    const screenFence = fenceFor(boundedScreen.text);
    const screenBody = `${boundedScreen.text}${boundedScreen.text.endsWith('\n') ? '' : '\n'}`;
    sections.push(`Visible screen:\n${screenFence}text\n${screenBody}${screenFence}`);
  }

  return separatedDraft(draft, sections.join('\n\n'));
}

export function writeBackTerminalSelection(
  draft: string,
  terminalId: string,
  shell: string,
  selectedText: string,
  replacement: string,
  mode: TerminalDraftWritebackMode
): TerminalDraftWritebackResult {
  if (!selectedText) {
    return {
      status: 'stale_selection',
      draft,
      reason: 'There is no current terminal selection to update.',
    };
  }

  if (mode === 'append') {
    return {
      status: 'applied',
      draft: separatedDraft(
        draft,
        formatBlock('Agent-proposed terminal replacement', terminalId, shell, replacement)
      ),
      reason: null,
    };
  }

  const insertedBlock = formatBlock(
    'Terminal selection',
    terminalId,
    shell,
    selectedText
  );
  const replacementBlock = formatBlock(
    'Agent-proposed terminal replacement',
    terminalId,
    shell,
    replacement
  );
  if (!draft) {
    return {
      status: 'applied',
      draft: replacementBlock,
      reason: null,
    };
  }

  const firstIndex = draft.indexOf(insertedBlock);
  if (firstIndex < 0) {
    return {
      status: 'not_inserted',
      draft,
      reason:
        'The draft is non-empty and does not contain this terminal excerpt; use append to preserve it.',
    };
  }
  if (draft.indexOf(insertedBlock, firstIndex + insertedBlock.length) >= 0) {
    return {
      status: 'ambiguous',
      draft,
      reason: 'The same terminal excerpt appears more than once in the composer draft.',
    };
  }

  return {
    status: 'applied',
    draft:
      draft.slice(0, firstIndex) +
      replacementBlock +
      draft.slice(firstIndex + insertedBlock.length),
    reason: null,
  };
}
