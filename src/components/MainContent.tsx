import { useState, useRef, useMemo, useEffect } from 'react';
import { listDir as listDirIpc } from '../ipc/fs';
import { rankWorkspaceFiles } from '../utils/chatContext';
import type { DirEntry } from '../types';
import {
  filterPendingForConversation,
  useConversationStore,
  type ConversationMessage,
  type PendingQuestion,
  type PendingApproval,
  type PendingPlanReview,
} from '../stores/conversationStore';
import { useAppStore } from '../stores/appStore';
import { toggleAuxTerminal } from '../stores/terminalActions';
import { useAutoScroll } from '../hooks/useAutoScroll';
import { MarkdownRenderer } from './MarkdownRenderer';
import { TokenSpeedHistory } from './TokenSpeedHistory';
import { ThinkingBubbleStack } from './ThinkingBubbleStack';
import {
  MessageSquare,
  Send,
  Layout,
  Bot,
  Zap,
  ChevronDown,
  ChevronRight,
  Brain,
  Wrench,
  FolderOpen,
  Layers,
  GitBranch,
  Settings,
  Terminal,
  Square,
  Check,
  ShieldAlert,
  HelpCircle,
  Copy,
  RotateCcw,
  ArrowDown,
  AlertCircle,
  X,
  FileText,
  Paperclip,
  Sparkles,
  MessageSquareQuote,
  RefreshCw,
} from 'lucide-react';
import { cn } from '../utils/cn';
import { userPrompts, stepHistory, isFailedTurn } from '../utils/promptHistory';
import { isLinux, isTauri } from '../utils/tauri';
import * as agentIpc from '../ipc/agent';
import {
  formatMessageDayLabel,
  formatMessageTimestamp,
  getActivitySpeaker,
} from '../utils/messagePresentation';
import {
  buildTranscriptItems,
  extractThinkBlocks,
} from '../utils/transcriptItems';
import {
  listenForWindowBlur,
  shouldShowInlineThinking,
  shouldShowThinkingBubbles,
} from '../utils/thinkingBubbles';
import {
  isStopIntentMessage,
  shouldBlurComposerForApprovalEscape,
} from '../utils/approvalShortcuts';

function summarizeToolCall(toolName: string, argsText?: string): string {
  if (!argsText) return toolName;
  try {
    const args = JSON.parse(argsText);
    const target =
      args.Path ||
      args.path ||
      args.CommandLine ||
      args.command ||
      args.query ||
      args.pattern ||
      args.Url ||
      args.url;
    if (typeof target === 'string' && target.trim()) {
      const compact = target.trim().replace(/\s+/g, ' ');
      const short = compact.length > 64 ? `${compact.slice(0, 61)}...` : compact;
      return `${toolName} · ${short}`;
    }
  } catch {
    // Ignore non-JSON args
  }
  return toolName;
}

function buildWebToolPreview(
  toolName: string,
  argsText: string | undefined,
  content: string
): { title: string; content: string; language?: string } {
  if (toolName === 'fetch_url' || toolName === 'search_web') {
    let target = '';
    try {
      const args = JSON.parse(argsText || '{}');
      target = (args.url || args.query || '').toString();
    } catch {
      // Ignore non-JSON args
    }
    const title =
      toolName === 'fetch_url'
        ? target || 'Fetched page'
        : target
          ? `Search: ${target}`
          : 'Search results';
    return { title, content, language: 'markdown' };
  }
  return { title: `Tool: ${toolName}`, content };
}

function MessageMeta({
  speaker,
  createdAt,
  align = 'left',
}: {
  speaker: string;
  createdAt?: string;
  align?: 'left' | 'right';
}) {
  const timestamp = formatMessageTimestamp(createdAt);
  return (
    <div
      className={cn(
        'flex items-center gap-1.5 mb-1 text-[11px]',
        align === 'right' && 'justify-end'
      )}
    >
      <span className="font-semibold text-gray-400">{speaker}</span>
      {timestamp && (
        <time dateTime={createdAt} className="text-gray-500 tabular-nums">
          {timestamp}
        </time>
      )}
    </div>
  );
}

function ThinkingBlock({
  content,
  defaultOpen = false,
  isLive = false,
}: {
  content: string;
  defaultOpen?: boolean;
  isLive?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const userToggledRef = useRef(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!userToggledRef.current) {
      setOpen(defaultOpen);
    }
  }, [defaultOpen]);

  useEffect(() => {
    if (open && isLive && scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [content, open, isLive]);

  if (!content) return null;
  return (
    <div className="my-1">
      <button
        type="button"
        onClick={() => {
          userToggledRef.current = true;
          setOpen((v) => !v);
        }}
        className="inline-flex items-center gap-1.5 py-0.5 text-xs text-gray-400 hover:text-gray-200 transition-colors"
      >
        {open ? (
          <ChevronDown className="w-3.5 h-3.5 text-gray-500" />
        ) : (
          <ChevronRight className="w-3.5 h-3.5 text-gray-500" />
        )}
        <Brain className={cn('w-3 h-3 text-gray-500', isLive && 'animate-pulse text-blue-400')} />
        <span>{isLive ? 'Thinking...' : 'Thought'}</span>
      </button>
      {open && (
        <div
          ref={scrollRef}
          className={cn(
            'mt-1 ml-1.5 pl-3 border-l border-gray-800 text-xs text-gray-400 whitespace-pre-wrap font-mono leading-relaxed select-text',
            isLive ? 'max-h-36 overflow-y-auto' : 'max-h-72 overflow-y-auto'
          )}
        >
          {content}
        </div>
      )}
    </div>
  );
}

function ToolCallCard({
  toolName,
  argsText,
  output,
  onPreview,
}: {
  toolName: string;
  argsText?: string;
  output?: string;
  onPreview?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const summary = useMemo(() => summarizeToolCall(toolName, argsText), [toolName, argsText]);
  const done = output !== undefined;

  return (
    <div className="my-0.5">
      <button
        type="button"
        onClick={() => setOpen(!open)}
        className="w-full flex items-center gap-2 py-1 px-1.5 -mx-1.5 rounded-md text-xs text-gray-400 hover:text-gray-200 hover:bg-white/[0.03] transition-colors text-left"
      >
        {done ? (
          <Check className="w-3.5 h-3.5 text-emerald-400/90 flex-shrink-0" />
        ) : (
          <Wrench className="w-3.5 h-3.5 text-blue-400 flex-shrink-0 animate-pulse" />
        )}
        <span className="font-mono text-[12px] truncate">{summary}</span>
        {!done && (
          <span className="text-[10px] text-amber-300/90 flex-shrink-0">running</span>
        )}
        {open ? (
          <ChevronDown className="w-3 h-3 ml-auto text-gray-500 flex-shrink-0" />
        ) : (
          <ChevronRight className="w-3 h-3 ml-auto text-gray-500 flex-shrink-0" />
        )}
      </button>
      {open && (
        <div className="ml-2 pl-3 my-1 border-l border-gray-800 space-y-2 text-xs font-mono select-text">
          {argsText && (
            <div>
              <div className="text-[10px] uppercase text-gray-500 mb-1">Arguments</div>
              <pre className="p-2 rounded bg-gray-900/90 text-gray-300 overflow-x-auto max-h-40">
                {argsText}
              </pre>
            </div>
          )}
          {output !== undefined && (
            <div>
              <div className="flex items-center justify-between mb-1">
                <span className="text-[10px] uppercase text-gray-500">Output</span>
                {onPreview && (
                  <button
                    type="button"
                    onClick={onPreview}
                    className="text-[11px] text-blue-400 hover:text-blue-300 underline"
                  >
                    Open in Pane
                  </button>
                )}
              </div>
              <pre className="p-2 rounded bg-gray-900/90 text-gray-200 overflow-x-auto max-h-60 whitespace-pre-wrap">
                {output}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export function AssistantActivityGroup({
  steps,
  toolResultsMap,
  isLive = false,
  createdAt,
  elapsedSec = 0,
  liveThinking = '',
  showInlineThinking = true,
  compact = false,
  onPreviewArtifact,
}: {
  steps: ConversationMessage[];
  toolResultsMap: Map<string, ConversationMessage>;
  isLive?: boolean;
  createdAt?: string;
  elapsedSec?: number;
  liveThinking?: string;
  showInlineThinking?: boolean;
  compact?: boolean;
  onPreviewArtifact: (title: string, content: string, language?: string) => void;
}) {
  const [open, setOpen] = useState(false);

  const totalTools = steps.reduce((acc, m) => acc + (m.tool_calls?.length || 0), 0);
  const speaker = getActivitySpeaker(steps);
  const timestamp =
    createdAt || steps[steps.length - 1]?.created_at;

  // Pick a concise 1-line status label (latest pending tool, or thinking)
  let statusText = isLive ? 'Thinking' : `Ran ${totalTools} ${totalTools === 1 ? 'step' : 'steps'}`;
  if (isLive) {
    let pendingTool: { name: string; args?: string } | null = null;
    for (let i = steps.length - 1; i >= 0; i--) {
      const tcs = steps[i].tool_calls;
      if (!tcs || tcs.length === 0) continue;
      for (let j = tcs.length - 1; j >= 0; j--) {
        const tc: any = tcs[j];
        if (!tc.id || !toolResultsMap.has(tc.id)) {
          pendingTool = {
            name: tc.function?.name || tc.name || 'tool',
            args:
              tc.function?.arguments ||
              (tc.arguments ? JSON.stringify(tc.arguments) : undefined),
          };
          break;
        }
      }
      if (pendingTool) break;
    }
    if (pendingTool) {
      statusText = summarizeToolCall(pendingTool.name, pendingTool.args);
    }
  } else if (totalTools === 0) {
    statusText = 'Thought';
  }

  const details = open && (
    <div className="mt-1 ml-1.5 pl-3 border-l border-gray-800/90 space-y-1.5">
      {steps.map((msg) => {
            const { thinking, body } = extractThinkBlocks(
              msg.content,
              msg.reasoning_content
            );
            return (
              <div key={msg.id} className="space-y-1">
                {thinking && showInlineThinking && <ThinkingBlock content={thinking} />}
                {body && (
                  <div className="text-xs text-gray-400 leading-relaxed">
                    <MarkdownRenderer content={body} />
                  </div>
                )}
                {msg.tool_calls &&
                  msg.tool_calls.map((tc: any, tcIdx: number) => {
                    const toolName = tc.function?.name || tc.name || 'tool';
                    const argsText =
                      tc.function?.arguments ||
                      JSON.stringify(tc.arguments || {}, null, 2);
                    const toolRes = tc.id ? toolResultsMap.get(tc.id) : undefined;
                    return (
                      <ToolCallCard
                        key={tc.id || tcIdx}
                        toolName={toolName}
                        argsText={argsText}
                        output={toolRes?.content}
                        onPreview={
                          toolRes?.content
                            ? () => {
                                const preview = buildWebToolPreview(toolName, argsText, toolRes.content);
                                onPreviewArtifact(preview.title, preview.content, preview.language);
                              }
                            : undefined
                        }
                      />
                    );
                  })}
              </div>
            );
          })}
          {isLive && liveThinking && showInlineThinking && (
            <ThinkingBlock content={liveThinking} defaultOpen isLive />
          )}
    </div>
  );

  if (compact) {
    return (
      <div className="max-w-4xl mx-auto">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          className="inline-flex items-center gap-1.5 py-0.5 text-[12px] text-gray-500 hover:text-gray-300 transition-colors max-w-full"
        >
          <Zap className="w-3 h-3 text-purple-400 flex-shrink-0" />
          <span className={cn('truncate', isLive && 'animate-pulse')}>{statusText}</span>
        </button>
        {details}
      </div>
    );
  }

  return (
    <div className="max-w-4xl mx-auto my-1.5">
      <MessageMeta speaker={speaker} createdAt={timestamp} />
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="inline-flex items-center gap-2 py-1 text-[13px] text-gray-400 hover:text-gray-200 transition-colors max-w-full"
      >
        <span className={cn('truncate', isLive && 'animate-pulse')}>{statusText}</span>
        {isLive && elapsedSec > 0 && (
          <span className="text-xs text-gray-500 tabular-nums flex-shrink-0">
            {elapsedSec}s
          </span>
        )}
        {open ? (
          <ChevronDown className="w-3.5 h-3.5 text-gray-500 flex-shrink-0" />
        ) : (
          <ChevronRight className="w-3.5 h-3.5 text-gray-500 flex-shrink-0" />
        )}
      </button>
      {details}
    </div>
  );
}

function AskQuestionWidget({
  item,
  onSubmit,
}: {
  item: PendingQuestion;
  onSubmit: (answers: Record<string, string[]>) => void;
}) {
  const [selected, setSelected] = useState<Record<string, string[]>>({});
  const [customText, setCustomText] = useState<Record<string, string>>({});

  const toggle = (qText: string, opt: string, multi?: boolean) => {
    setSelected((prev) => {
      const cur = prev[qText] || [];
      if (multi) {
        return {
          ...prev,
          [qText]: cur.includes(opt) ? cur.filter((x) => x !== opt) : [...cur, opt],
        };
      }
      return { ...prev, [qText]: [opt] };
    });
  };

  const handleSubmit = () => {
    const merged: Record<string, string[]> = { ...selected };
    for (const q of item.questions) {
      const custom = (customText[q.question] || '').trim();
      if (custom) {
        merged[q.question] = [...(merged[q.question] || []), custom];
      }
    }
    onSubmit(merged);
  };

  return (
    <div className="my-3 p-4 rounded-xl border border-blue-500/40 bg-blue-950/20 space-y-3 animate-fade-in">
      <div className="flex items-center gap-2 text-sm font-medium text-blue-300">
        <HelpCircle className="w-4 h-4 animate-pulse-subtle" />
        <span>Agent Question</span>
      </div>
      {item.questions.map((q) => (
        <div key={q.question} className="space-y-2">
          <p className="text-sm text-white">{q.question}</p>
          <div className="flex flex-wrap gap-2">
            {q.options.map((opt) => {
              const isSel = (selected[q.question] || []).includes(opt);
              return (
                <button
                  key={opt}
                  type="button"
                  onClick={() => toggle(q.question, opt, q.is_multi_select)}
                  className={cn(
                    'px-3 py-1.5 rounded-lg text-xs border transition-colors flex items-center gap-1.5',
                    isSel
                      ? 'bg-blue-600 border-blue-500 text-white'
                      : 'bg-gray-900 border-gray-700 text-gray-300 hover:border-gray-500'
                  )}
                >
                  {isSel && <Check className="w-3 h-3" />}
                  {opt}
                </button>
              );
            })}
          </div>
          <input
            type="text"
            value={customText[q.question] || ''}
            onChange={(e) =>
              setCustomText((prev) => ({ ...prev, [q.question]: e.target.value }))
            }
            placeholder="Or type a custom answer..."
            className="w-full px-3 py-1.5 bg-gray-900/90 border border-gray-800 rounded-lg text-xs text-white placeholder-gray-500 focus:outline-none focus:border-blue-500"
          />
        </div>
      ))}
      <button
        type="button"
        onClick={handleSubmit}
        className="px-4 py-1.5 bg-blue-600 hover:bg-blue-500 text-white text-xs font-medium rounded-lg transition-colors"
      >
        Submit Answer
      </button>
    </div>
  );
}

function CommandApprovalWidget({
  item,
  onDecision,
  onAlwaysAllow,
  position,
}: {
  item: PendingApproval;
  onDecision: (approved: boolean) => void;
  onAlwaysAllow?: (pattern: string) => void;
  position: string;
}) {
  return (
    <div className="my-3 p-4 rounded-xl border border-amber-500/40 bg-amber-950/20 space-y-2 animate-fade-in">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 text-sm font-medium text-amber-300 flex-wrap">
          <ShieldAlert className="w-4 h-4 animate-pulse-subtle" />
          <span>Approve Command Execution?</span>
          {item.source_label && (
            <span className="px-2 py-0.5 text-[11px] rounded-full bg-amber-500/15 border border-amber-500/30 text-amber-200">
              {item.source_label}
            </span>
          )}
        </div>
        <span className="text-[11px] text-gray-500 tabular-nums">{position}</span>
      </div>
      <p className="text-xs text-gray-300">{item.summary}</p>
      <pre className="p-2 rounded bg-gray-950 border border-gray-800 text-xs font-mono text-amber-200 overflow-x-auto select-text">
        {item.command}
      </pre>
      <div className="flex flex-wrap gap-2 pt-1">
        <button
          type="button"
          onClick={() => onDecision(true)}
          className="px-3 py-1.5 bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-medium rounded-lg transition-colors"
        >
          Approve
        </button>
        {item.allowlist_suggestion && onAlwaysAllow && (
          <button
            type="button"
            onClick={() => onAlwaysAllow(item.allowlist_suggestion!)}
            title={`Add "${item.allowlist_suggestion}" to global command allowlist and run`}
            className="px-3 py-1.5 bg-blue-600/85 hover:bg-blue-500 text-white text-xs font-medium rounded-lg transition-colors"
          >
            Always allow &ldquo;{item.allowlist_suggestion}&rdquo;
          </button>
        )}
        <button
          type="button"
          onClick={() => onDecision(false)}
          className="px-3 py-1.5 bg-red-600/80 hover:bg-red-500 text-white text-xs font-medium rounded-lg transition-colors"
        >
          Deny
        </button>
      </div>
    </div>
  );
}

function PlanReviewWidget({
  item,
  onOpenArtifact,
  onDecision,
}: {
  item: PendingPlanReview;
  onOpenArtifact: () => void;
  onDecision: (approved: boolean, feedback?: string) => void;
}) {
  const [feedback, setFeedback] = useState('');

  return (
    <div className="my-3 p-4 rounded-xl border border-indigo-500/40 bg-indigo-950/25 space-y-3 animate-fade-in">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 text-sm font-semibold text-indigo-300">
          <FileText className="w-4 h-4 animate-pulse-subtle" />
          <span>Implementation Plan Ready for Review</span>
        </div>
        <button
          type="button"
          onClick={onOpenArtifact}
          className="px-2.5 py-1 rounded-lg bg-indigo-500/20 hover:bg-indigo-500/30 text-indigo-200 text-xs font-medium transition-colors"
        >
          Open Plan in Auxiliary Pane
        </button>
      </div>
      <p className="text-xs text-gray-300">{item.summary}</p>
      <div className="max-h-48 overflow-y-auto p-3 rounded-lg bg-gray-950/80 border border-gray-800 text-xs">
        <MarkdownRenderer content={item.content} />
      </div>
      <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-2 pt-1">
        <button
          type="button"
          onClick={() => onDecision(true)}
          className="px-4 py-1.5 bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-medium rounded-lg transition-colors flex items-center justify-center gap-1.5"
        >
          <Check className="w-3.5 h-3.5" />
          Proceed with Plan
        </button>
        <input
          type="text"
          value={feedback}
          onChange={(e) => setFeedback(e.target.value)}
          placeholder="Or type requested changes to steer the plan..."
          className="flex-1 px-3 py-1.5 bg-gray-900 border border-gray-700 rounded-lg text-xs text-white placeholder-gray-500 focus:outline-none focus:border-indigo-500"
        />
        <button
          type="button"
          onClick={() => onDecision(false, feedback.trim() || 'Please revise the plan.')}
          className="px-3 py-1.5 bg-amber-600/80 hover:bg-amber-500 text-white text-xs font-medium rounded-lg transition-colors"
        >
          Request Changes
        </button>
      </div>
    </div>
  );
}

const SLASH_COMMANDS = [
  { cmd: '/plan', desc: 'Create a structured implementation plan with Proceed / Review gate' },
  { cmd: '/compact', desc: 'Compact context into a checkpoint (optionally: /compact <next instructions>)' },
  { cmd: '/goal', desc: 'Run an autonomous multi-step goal loop until complete' },
  { cmd: '/grill-me', desc: 'Align on a plan through an interactive design interview' },
  { cmd: '/boost', desc: 'Deep thinking, multi-perspective analysis, and rigorous verification' },
  { cmd: '/teamwork', desc: 'Orchestrate a team of specialist subagents in parallel' },
  { cmd: '/swarm', desc: 'Spawn parallel swarm workers collaborating on a shared board' },
  { cmd: '/learn', desc: 'Persist a correction or setup into project rules or SKILL.md' },
  { cmd: '/schedule', desc: 'Run an instruction on a recurring cron schedule or timer' },
  { cmd: '/browser', desc: 'Delegate web navigation and UI testing to the browser subagent' },
];
const INHERITED_CONTEXT_FALLBACK = 262144;
// Mirrors INHERITED_CONTEXT_HEADROOM_PERCENT in the Rust core: when inheriting,
// the agent works in 80% of the provider window and reserves the rest as
// headroom for the reply, unpersisted tool results, and estimate drift.
const INHERITED_CONTEXT_HEADROOM_PERCENT = 80;

export function MainContent() {
  const {
    conversations,
    activeConversationId,
    activeConversation,
    activeWorktreeMode,
    setActiveWorktreeMode,
    moveConversationToProject,
    activeTaskId,
    isStreaming,
    isStopping,
    streamingContent,
    streamingReasoning,
    streamingMessageId,
    pendingQuestions,
    pendingApprovals,
    pendingPlanReviews,
    thinkingBubbles,
    telemetry,
    tokenSpeedHistoryByConversation,
    pendingReferencesByConversation,
    addReferencedConversation,
    removeReferencedConversation,
    clearReferencedConversations,
    setActiveConversation,
    sendMessage,
    regenerateLastResponse,
    retryLastPrompt,
    stopActiveConversation,
    createConversation,
    setConversationReasoningEffort,
    answerQuestion,
    approveCommand,
    submitPlanReview,
    clearError,
    dismissThinkingBubble,
    clearThinkingBubbles,
    loading,
    error,
  } = useConversationStore();

  const {
    config,
    fetchConfig,
    activeWorkspace,
    setActiveWorkspace,
    setActiveProject,
    setProjectModalOpen,
    workspaceFiles,
    fetchWorkspaceFiles,
    providers,
    models,
    selectedModel,
    setSelectedModel,
    activeProviderId,
    setActiveProvider,
    refreshProviderModels,
    skills,
    mcpServers,
    artifactPaneOpen,
    artifactPaneTab,
    toggleArtifactPane,
    setActiveArtifact,
    setSettingsOpen,
    composerDraft: input,
    setComposerDraft: setInput,
  } = useAppStore();

  const projects = config.workspace.projects || [];
  const thinkingDisplay = config.ui.thinking_display ?? 'inline';
  const showInlineThinking = shouldShowInlineThinking(thinkingDisplay);
  const compactMode = config.ui.compact_mode ?? false;
  const showThinkingBubbles = shouldShowThinkingBubbles(thinkingDisplay);
  const visiblePendingQuestions = filterPendingForConversation(
    pendingQuestions,
    activeConversationId
  );
  const visiblePendingApprovals = filterPendingForConversation(
    pendingApprovals,
    activeConversationId
  );
  const otherConversationApprovals = pendingApprovals.filter(
    (a) => a.conversation_id !== activeConversationId
  );
  const visiblePendingPlanReviews = filterPendingForConversation(
    pendingPlanReviews,
    activeConversationId
  );
  const activeProjectId = activeConversation
    ? activeConversation.project_id ?? null
    : config.workspace.active_project_id || null;
  const activeProject = projects.find((p) => p.id === activeProjectId) || null;
  const chatDisplayName = config.ui.display_name?.trim() || 'User';
  const isKnowledgeWorkLayout = config.workspace.interface_layout === 'knowledge_work';
  const currentWorktreeMode =
    activeConversation?.worktree_mode ||
    activeWorktreeMode ||
    activeProject?.settings?.default_worktree_mode ||
    'local';

  const [refreshingModels, setRefreshingModels] = useState(false);
  const [showSlashPicker, setShowSlashPicker] = useState(false);
  const [slashIndex, setSlashIndex] = useState(0);
  const [showFilePicker, setShowFilePicker] = useState(false);
  const [dragActive, setDragActive] = useState(false);
  const [fileFilter, setFileFilter] = useState('');
  const [mentionFiles, setMentionFiles] = useState<{ root: string; entries: DirEntry[] } | null>(null);
  const [mentionSel, setMentionSel] = useState(0);
  const [attachments, setAttachments] = useState<
    Array<{ name: string; type: string; content: string; isImage: boolean }>
  >([]);
  const [copiedMsgId, setCopiedMsgId] = useState<string | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const composerRowRef = useRef<HTMLDivElement>(null);
  const [showSideGauges, setShowSideGauges] = useState(true);

  useEffect(() => {
    return listenForWindowBlur(clearThinkingBubbles);
  }, [clearThinkingBubbles]);

  useEffect(() => {
    const el = composerRowRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const update = () => setShowSideGauges(el.getBoundingClientRect().width >= 740);
    update();
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        setShowSideGauges(entry.contentRect.width >= 740);
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const { containerRef, bottomRef, showScrollButton, scrollToBottom, handleScroll } =
    useAutoScroll([
      activeConversation?.messages.length,
      activeConversation?.archived_messages?.length,
      streamingContent,
      streamingReasoning,
      visiblePendingQuestions.length,
      visiblePendingApprovals.length,
    ]);

  const activeProvider =
    providers.find((p) => p.id === activeProviderId) || providers[0] || null;
  const providerError =
    activeProvider &&
    typeof activeProvider.status === 'object' &&
    'error' in activeProvider.status
      ? activeProvider.status.error
      : null;

  const slashItems = useMemo(() => {
    const query = input.startsWith('/') ? input.slice(1).toLowerCase() : '';
    const base = SLASH_COMMANDS.map((c) => ({ cmd: c.cmd, desc: c.desc }));
    const skillCmds = skills.slice(0, 10).map((s) => ({
      cmd: `/${s.name}`,
      desc: s.description.slice(0, 75),
    }));
    return [...base, ...skillCmds].filter(
      (item) => !query || item.cmd.toLowerCase().includes(query)
    );
  }, [input, skills]);

  const matchingMentions = useMemo(() => {
    const q = fileFilter.toLowerCase();
    const items: Array<{ category: string; label: string; value: string; sub: string }> = [];

    // 1. Files & Folders
    for (const f of rankWorkspaceFiles(
      mentionFiles?.entries ?? workspaceFiles,
      fileFilter,
      mentionFiles?.root ?? '',
      6
    )) {
      items.push({
        category: f.is_dir ? 'Folder' : 'File',
        label: f.name,
        value: f.path,
        sub: f.rel,
      });
    }

    // 2. Project Folders
    for (const pf of activeProject?.folders || []) {
      if (!q || pf.name.toLowerCase().includes(q) || pf.path.toLowerCase().includes(q)) {
        items.push({
          category: 'Project Folder',
          label: pf.name,
          value: pf.path,
          sub: pf.git_branch ? `${pf.path} (${pf.git_branch})` : pf.path,
        });
      }
    }

    // 3. Previous Conversations (search all conversations, bind by ID)
    for (const c of conversations) {
      if (c.id === activeConversationId) continue;
      if (!q || c.title.toLowerCase().includes(q)) {
        items.push({
          category: 'Conversation',
          label: c.title,
          value: `conversation:${c.id}`,
          sub: `${c.messages.length} msgs`,
        });
      }
    }

    // 4. Rules & Skills
    for (const ruleName of ['SUPER.md', 'SUPERGRAVITY.md', 'AGENTS.md']) {
      if (!q || ruleName.toLowerCase().includes(q) || 'rule'.includes(q)) {
        items.push({
          category: 'Rule',
          label: ruleName,
          value: `rule:${ruleName}`,
          sub: 'Workspace Rule',
        });
      }
    }

    // 5. MCP Servers & Tools
    for (const srv of mcpServers) {
      if (!q || srv.name.toLowerCase().includes(q) || 'mcp'.includes(q)) {
        items.push({
          category: 'MCP',
          label: srv.name,
          value: `mcp:${srv.name}`,
          sub: `${srv.tools?.length || 0} tools`,
        });
      }
    }

    return items.slice(0, 10);
  }, [
    workspaceFiles,
    mentionFiles,
    fileFilter,
    activeProject?.folders,
    conversations,
    activeConversationId,
    mcpServers,
  ]);

  const adjustTextareaHeight = () => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(180, Math.max(48, el.scrollHeight))}px`;
  };

  const [historyIndex, setHistoryIndex] = useState(-1);
  const historyDraft = useRef('');
  useEffect(() => {
    setHistoryIndex(-1);
  }, [activeConversationId]);

  const handleInputChange = (val: string) => {
    setInput(val);
    setHistoryIndex(-1);
    const isSlash = val.startsWith('/') && !val.includes(' ');
    setShowSlashPicker(isSlash);
    if (isSlash) {
      setSlashIndex(0);
    }

    const atMatch = /(?:^|\s)@([^\s]*)$/.exec(val);
    if (atMatch) {
      setFileFilter(atMatch[1] || '');
      setMentionSel(0);
      if (!showFilePicker) {
        const effectiveWs =
          activeConversation?.workspace_path ||
          activeProject?.folders?.[0]?.path ||
          activeWorkspace;
        if (effectiveWs) {
          listDirIpc({
            path: effectiveWs,
            recursive: true,
            ignore_patterns: useAppStore.getState().config.workspace.ignored_patterns,
          })
            .then((res) => setMentionFiles({ root: effectiveWs, entries: res.entries }))
            .catch(() => {});
        }
      }
      setShowFilePicker(true);
    } else {
      setShowFilePicker(false);
    }

    setTimeout(adjustTextareaHeight, 0);
  };

  const insertFileMention = (item: { category: string; label: string; value: string }) => {
    if (item.category === 'Conversation' && item.value.startsWith('conversation:')) {
      const refId = item.value.slice('conversation:'.length);
      const targetId = activeConversationId;
      if (targetId && refId) {
        addReferencedConversation(targetId, { conversation_id: refId, title: item.label });
      }
      const replaced = input.replace(/(?:^|\s)@([^\s]*)$/, (m) => (m.startsWith(' ') ? ' ' : ''));
      setInput(replaced);
      setShowFilePicker(false);
      textareaRef.current?.focus();
      return;
    }
    const replaced = input.replace(/(?:^|\s)@([^\s]*)$/, (m) => {
      const prefix = m.startsWith(' ') ? ' ' : '';
      return `${prefix}@${item.value} `;
    });
    setInput(replaced);
    setShowFilePicker(false);
    textareaRef.current?.focus();
  };

  const handleFilesAttached = (fileList: FileList | null) => {
    if (!fileList || fileList.length === 0) return;
    Array.from(fileList).forEach((file) => {
      const isImage = file.type.startsWith('image/');
      const reader = new FileReader();
      reader.onload = () => {
        const res = typeof reader.result === 'string' ? reader.result : '';
        setAttachments((prev) => [
          ...prev,
          { name: file.name, type: file.type || 'text/plain', content: res, isImage },
        ]);
      };
      if (isImage) {
        reader.readAsDataURL(file);
      } else {
        reader.readAsText(file);
      }
    });
  };

  // Attach files dropped from the OS (file paths, not File objects).
  // Needed on Linux/WebKitGTK where native HTML5 drag events never fire.
  const handleDroppedPaths = async (droppedPaths: string[]) => {
    let paths = droppedPaths;
    if (paths.length === 0) return;
    const ws = (
      activeConversation?.workspace_path ||
      activeProject?.folders?.[0]?.path ||
      activeWorkspace ||
      ''
    ).replace(/\/+$/, '');
    const inWs = ws ? paths.filter((p) => p === ws || p.startsWith(`${ws}/`)) : [];
    if (inWs.length > 0) {
      const sep = input && !/\s$/.test(input) ? ' ' : '';
      setInput(`${input}${sep}${inWs.map((p) => `@${p}`).join(' ')} `);
      textareaRef.current?.focus();
    }
    paths = paths.filter((p) => !inWs.includes(p));
    const { readFile } = await import('../ipc/fs');
    const { basename } = await import('@tauri-apps/api/path');
    for (const p of paths) {
      try {
        const name = await basename(p);
        const ext = name.split('.').pop()?.toLowerCase() ?? '';
        const mimeMap: Record<string, string> = {
          png: 'image/png',
          jpg: 'image/jpeg',
          jpeg: 'image/jpeg',
          gif: 'image/gif',
          webp: 'image/webp',
          bmp: 'image/bmp',
          svg: 'image/svg+xml',
        };
        const mime = mimeMap[ext] ?? 'application/octet-stream';
        const isImage = mime.startsWith('image/');
        const res = await readFile({ path: p });
        const content = res.is_binary
          ? `data:${mime};base64,${res.content_base64 ?? ''}`
          : res.content;
        setAttachments((prev) => [...prev, { name, type: mime, content, isImage }]);
      } catch (err) {
        console.error('Failed to attach dropped file', p, err);
      }
    }
  };

  const droppedPathsRef = useRef(handleDroppedPaths);
  droppedPathsRef.current = handleDroppedPaths;
  const composerFormRef = useRef<HTMLFormElement>(null);

  // A file dropped outside a drop target would make the webview navigate to it.
  useEffect(() => {
    const blockStrayDrop = (e: DragEvent) => e.preventDefault();
    window.addEventListener('dragover', blockStrayDrop);
    window.addEventListener('drop', blockStrayDrop);
    return () => {
      window.removeEventListener('dragover', blockStrayDrop);
      window.removeEventListener('drop', blockStrayDrop);
    };
  }, []);

  // Listen for OS-level drag & drop forwarded from Rust (tauri://drag-*).
  // On Linux/WebKitGTK the native HTML5 onDrop never fires, so this is the
  // only path that delivers dropped files.
  useEffect(() => {
    if (!isTauri()) return;
    let unlistenDrop: (() => void) | undefined;
    let unlistenLeave: (() => void) | undefined;
    let cancelled = false;
    (async () => {
      const { listen } = await import('@tauri-apps/api/event');
      if (cancelled) return;
      // Tauri 2 sends { paths, position }; older builds sent a bare array.
      unlistenDrop = await listen<{ paths: string[]; position: { x: number; y: number } }>(
        'tauri://drag-drop',
        (e) => {
          setDragActive(false);
          const { paths, position } = e.payload ?? {};
          if (!paths?.length || !position) return;
          // shortcut: wry passes view coordinates through unscaled; verify on a HiDPI Linux host.
          const hit = document.elementFromPoint(position.x, position.y);
          if (!composerFormRef.current?.contains(hit)) return;
          void droppedPathsRef.current(paths);
        }
      );
      unlistenLeave = await listen('tauri://drag-leave', () => {
        setDragActive(false);
      });
    })();
    return () => {
      cancelled = true;
      unlistenDrop?.();
      unlistenLeave?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const handleSelectWorkspace = async () => {
    if (isTauri()) {
      try {
        const { open } = await import('@tauri-apps/plugin-dialog');
        const dir = await open({ directory: true, multiple: false });
        if (typeof dir === 'string') {
          setActiveWorkspace(dir);
          fetchWorkspaceFiles(dir, false);
        }
      } catch (e) {
        console.error('Folder dialog error:', e);
      }
    }
  };

  const submitPromptText = async (rawPrompt: string) => {
    if (!rawPrompt.trim() && attachments.length === 0) return;

    // B6 runtime stop gate: typing a standalone stop command while a turn is
    // running halts the active task immediately instead of queuing advisory text.
    if (isStreaming && attachments.length === 0 && isStopIntentMessage(rawPrompt)) {
      setInput('');
      setHistoryIndex(-1);
      setShowSlashPicker(false);
      setShowFilePicker(false);
      if (textareaRef.current) {
        textareaRef.current.style.height = 'auto';
      }
      await stopActiveConversation(activeConversationId);
      return;
    }

    const effectiveProjId = activeConversation
      ? activeConversation.project_id ?? null
      : activeProjectId;
    const effectiveProj = effectiveProjId
      ? projects.find((p) => p.id === effectiveProjId) || null
      : null;
    const effectiveWs = activeConversation
      ? activeConversation.workspace_path || effectiveProj?.folders?.[0]?.path || undefined
      : activeProject?.folders?.[0]?.path || (activeWorkspace !== '.' ? activeWorkspace : undefined);
    const effectiveMode = isKnowledgeWorkLayout ? 'local' : currentWorktreeMode;

    let convId = activeConversationId;
    if (!convId) {
      const created = await createConversation(
        (rawPrompt || attachments[0]?.name || 'New Conversation').slice(0, 40),
        undefined,
        effectiveWs,
        effectiveProjId,
        effectiveMode
      );
      if (!created) return;
      convId = created.id;
    }

    // Persist chat attachments to brain/<conv>/uploads/ so they survive as artifacts.
    if (isTauri() && attachments.length > 0) {
      await Promise.all(
        attachments.map(async (att) => {
          let base64 = att.content;
          if (att.isImage && base64.startsWith('data:')) {
            base64 = base64.split(',').pop() ?? base64;
          } else if (!att.isImage) {
            base64 = btoa(unescape(encodeURIComponent(att.content)));
          }
          await agentIpc.saveUpload(convId, att.name, base64).catch((err) =>
            console.error(`Failed to persist upload ${att.name}`, err)
          );
        })
      );
    }

    let prompt = rawPrompt;
    const imageDataUrls: string[] = attachments
      .filter((att) => att.isImage)
      .map((att) => att.content);
    if (attachments.length > 0) {
      const blocks = attachments.map((att) =>
        att.isImage
          ? `<attached_image name="${att.name}" mime="${att.type}" data_url="${att.content.slice(0, 128)}..." />`
          : `<attached_file name="${att.name}" mime="${att.type}">\n${att.content}\n</attached_file>`
      );
      prompt = `${prompt}\n\n${blocks.join('\n')}`.trim();
    }
    // Strip attached_image tags from stored/displayed content; full images render from message.images
    prompt = prompt.replace(/<attached_image[^>]*>\s*/g, '');
    if (prompt === '/compact' || prompt.startsWith('/compact ')) {
      // Pass bare `/compact` (compact and stop) or `/compact <instructions>`
      // (compact and continue) straight to the agent backend.
      prompt = prompt.trim();
    }

    setInput('');
    setAttachments([]);
    setShowSlashPicker(false);
    setShowFilePicker(false);
    if (textareaRef.current) {
      textareaRef.current.style.height = 'auto';
    }

    const pendingRefs = (pendingReferencesByConversation[convId] || []).map((r) => ({
      conversation_id: r.conversation_id,
      excerpt: r.excerpt,
    }));
    clearReferencedConversations(convId);

    await sendMessage(
      convId,
      prompt,
      activeProviderId || undefined,
      selectedModel || undefined,
      effectiveWs,
      effectiveProjId,
      effectiveMode,
      imageDataUrls,
      pendingRefs
    );
  };

  const handleSendMessage = async (e: React.FormEvent) => {
    e.preventDefault();
    await submitPromptText(input);
  };

  const handleCopyMessage = (id: string, text: string) => {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      navigator.clipboard.writeText(text).catch(() => {});
    }
    setCopiedMsgId(id);
    setTimeout(() => setCopiedMsgId(null), 1500);
  };

  // Pair assistant tool_calls with subsequent tool messages, deduplicating by message id
  // so an active user prompt pinned verbatim after intra-turn compaction never renders twice.
  const transcriptMessages = useMemo(() => {
    const combined = [
      ...(activeConversation?.archived_messages || []),
      ...(activeConversation?.messages || []),
    ];
    const seen = new Set<string>();
    return combined.filter((m) => {
      if (seen.has(m.id)) return false;
      seen.add(m.id);
      return true;
    });
  }, [activeConversation?.archived_messages, activeConversation?.messages]);

  const toolResultsMap = useMemo(() => {
    const map = new Map<string, ConversationMessage>();
    for (const m of transcriptMessages) {
      if (m.role === 'tool' && m.tool_call_id) {
        map.set(m.tool_call_id, m);
      }
    }
    return map;
  }, [transcriptMessages]);

  const visibleMessages = useMemo(() => {
    const filtered = transcriptMessages.filter(
      (m) => m.role !== 'tool' && m.role !== 'system'
    );
    if (!isStreaming || !streamingMessageId) return filtered;
    return filtered.map((m) => {
      if (m.id !== streamingMessageId || (m.tool_calls?.length || 0) > 0) {
        return m;
      }
      const nextContent =
        streamingContent.length > (m.content?.length || 0)
          ? streamingContent
          : m.content;
      const nextReasoning =
        streamingReasoning.length > (m.reasoning_content?.length || 0)
          ? streamingReasoning
          : m.reasoning_content;
      if (nextContent === m.content && nextReasoning === m.reasoning_content) {
        return m;
      }
      return { ...m, content: nextContent, reasoning_content: nextReasoning };
    });
  }, [
    transcriptMessages,
    isStreaming,
    streamingMessageId,
    streamingContent,
    streamingReasoning,
  ]);

  const [stepElapsedSec, setStepElapsedSec] = useState(0);
  const [stepStartedAt, setStepStartedAt] = useState<string | null>(null);
  const stepKey = isStreaming
    ? `${streamingMessageId ?? ''}:${visibleMessages.length}:${toolResultsMap.size}`
    : '';
  useEffect(() => {
    if (!isStreaming) {
      setStepElapsedSec(0);
      setStepStartedAt(null);
      return;
    }
    const start = Date.now();
    setStepStartedAt(new Date(start).toISOString());
    setStepElapsedSec(0);
    const id = setInterval(() => {
      setStepElapsedSec(Math.floor((Date.now() - start) / 1000));
    }, 1000);
    return () => clearInterval(id);
  }, [isStreaming, stepKey]);

  const renderItems = useMemo(
    () => buildTranscriptItems(visibleMessages, isStreaming),
    [visibleMessages, isStreaming]
  );

  return (
    <main className="flex flex-1 h-full flex-col bg-[#0b0f17] relative min-w-0">
      {/* Header */}
      <header className="flex items-center justify-between px-4 py-2.5 border-b border-gray-800/80 bg-[#0d121c]/90 backdrop-blur z-10 gap-2 flex-wrap sm:flex-nowrap animate-fade-in">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="w-7 h-7 rounded-lg bg-blue-500/15 border border-blue-500/30 flex items-center justify-center text-blue-400 flex-shrink-0 animate-pulse-subtle">
            <Bot className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <h2 className="font-semibold text-white text-xs sm:text-sm truncate">
              {activeConversation?.title || 'Supergravity Local'}
            </h2>
            <p className="text-[11px] text-gray-400 truncate">
              {transcriptMessages.length} messages
              {activeProvider ? ` • ${activeProvider.name}` : ''}
            </p>
          </div>
        </div>

        {/* Project & Workspace Selector */}
        <div className="flex items-center gap-1.5 flex-wrap">
          <div className="flex items-center gap-1.5 bg-gray-900/90 border border-gray-800 rounded-lg px-2 py-1">
            <Layers className="w-3.5 h-3.5 text-indigo-400 flex-shrink-0" />
            <select
              aria-label="Conversation Project"
              value={activeProjectId || ''}
              onChange={async (e) => {
                const nextProjId = e.target.value || null;
                await setActiveProject(nextProjId);
                if (activeConversationId) {
                  const targetProj = projects.find((p) => p.id === nextProjId);
                  await moveConversationToProject(
                    activeConversationId,
                    nextProjId,
                    targetProj?.folders?.[0]?.path || activeWorkspace
                  );
                }
              }}
              style={{ colorScheme: 'dark' }}
              className="appearance-none bg-transparent text-xs text-gray-200 focus:outline-none max-w-[140px] truncate"
              title="Assign or switch Project for this conversation"
            >
              <option value="">No Project (Single Workspace)</option>
              {projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} ({p.folders.length}f)
                </option>
              ))}
            </select>
            <button
              type="button"
              onClick={() => setProjectModalOpen(true, activeProjectId)}
              className="text-[11px] text-indigo-400 hover:text-indigo-300 px-1 font-medium flex-shrink-0"
              title={activeProject ? `Configure Project ${activeProject.name}` : 'Create New Project'}
            >
              {activeProject ? 'Edit' : '+Project'}
            </button>
          </div>

          <div className="flex items-center gap-1.5 bg-gray-900/90 border border-gray-800 rounded-lg px-2.5 py-1 max-w-[220px] sm:max-w-xs min-w-0">
            <FolderOpen className="w-3.5 h-3.5 text-blue-400 flex-shrink-0" />
            <input
              value={
                activeConversation
                  ? activeConversation.workspace_path || ''
                  : activeWorkspace === '.'
                    ? ''
                    : activeWorkspace
              }
              readOnly={!!activeConversation}
              placeholder="Standalone (brain)"
              onChange={(e) => {
                if (!activeConversation) {
                  setActiveWorkspace(e.target.value);
                }
              }}
              aria-label="Active Workspace Path"
              className="bg-transparent text-xs text-gray-200 focus:outline-none w-20 sm:w-32 truncate font-mono placeholder-gray-500"
              title={
                activeConversation
                  ? 'Conversation workspace (use Browse to move)'
                  : 'Active Workspace Path'
              }
            />
            <button
              type="button"
              onClick={handleSelectWorkspace}
              className="text-[11px] text-blue-400 hover:text-blue-300 px-1 font-medium flex-shrink-0"
              title="Browse folder"
            >
              Browse
            </button>
          </div>
        </div>

        {/* Quick View Actions */}
        <div className="flex items-center gap-1 flex-shrink-0">
          <button
            type="button"
            onClick={toggleArtifactPane}
            className={cn(
              'p-2 rounded-lg transition-colors',
              artifactPaneOpen
                ? 'bg-blue-600/20 text-blue-400'
                : 'text-gray-400 hover:text-white hover:bg-gray-800'
            )}
            aria-label="Toggle Artifact & File Pane"
            title="Toggle Artifact & File Pane (Ctrl+Shift+A)"
          >
            <Layout className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={toggleAuxTerminal}
            className={cn(
              'p-2 rounded-lg transition-colors',
              artifactPaneOpen && artifactPaneTab === 'terminal'
                ? 'bg-blue-600/20 text-blue-400'
                : 'text-gray-400 hover:text-white hover:bg-gray-800'
            )}
            aria-label="Toggle Terminal"
            title="Toggle Terminal (Ctrl+`)"
          >
            <Terminal className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => setSettingsOpen(true, 'providers')}
            className="p-2 text-gray-400 hover:text-white hover:bg-gray-800 rounded-lg transition-colors"
            aria-label="Local LLM, MCP & Skills Settings"
            title="Settings (Ctrl+,)"
          >
            <Settings className="w-4 h-4" />
          </button>
        </div>
      </header>

      {showThinkingBubbles && (
        <ThinkingBubbleStack
          bubbles={thinkingBubbles}
          onDismiss={dismissThinkingBubble}
        />
      )}

      {/* Inline Provider / Task Error Banners */}
      {(error || providerError) && (
        <div
          role="alert"
          className="px-4 py-2 bg-red-950/60 border-b border-red-500/30 flex items-center justify-between gap-3 text-xs text-red-200 z-10"
        >
          <div className="flex items-center gap-2 min-w-0">
            <AlertCircle className="w-4 h-4 text-red-400 flex-shrink-0" />
            <span className="truncate">
              {error || `Provider ${activeProvider?.name}: ${providerError}`}
            </span>
          </div>
          <div className="flex items-center gap-2 flex-shrink-0">
            <button
              type="button"
              onClick={() => setSettingsOpen(true, 'providers')}
              className="px-2 py-0.5 rounded bg-red-500/20 hover:bg-red-500/30 text-red-200 font-medium"
            >
              Configure Provider
            </button>
            {error && (
              <button
                type="button"
                onClick={clearError}
                className="p-0.5 text-red-300 hover:text-white rounded"
                aria-label="Dismiss error"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        </div>
      )}

      {/* Messages Area */}
      <div
        ref={containerRef}
        onScroll={handleScroll}
        className="flex-1 overflow-y-auto px-4 sm:px-6 py-5 space-y-5 min-h-0"
      >
        {visibleMessages.length === 0 && !isStreaming && !loading && (
          <div className="flex flex-col items-center justify-center h-full max-w-xl mx-auto text-center px-4 animate-fade-in">
            <div className="w-12 h-12 rounded-2xl bg-gradient-to-br from-blue-500/20 to-indigo-500/20 border border-blue-500/30 flex items-center justify-center text-blue-400 mb-4 animate-pulse-subtle">
              <Sparkles className="w-6 h-6" />
            </div>
            <h3 className="text-base font-semibold text-white mb-1">
              Ready to build with {activeProvider?.name || 'your Local LLM'}
            </h3>
            <p className="text-xs text-gray-400 mb-6">
              Ask questions, edit files, run terminal commands, or use slash commands like{' '}
              <code className="text-blue-400 font-mono">/plan</code> and{' '}
              <code className="text-blue-400 font-mono">/goal</code>.
            </p>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 w-full text-left">
              {[
                {
                  title: 'Plan a feature',
                  prompt: '/plan Audit the current workspace structure and propose improvements',
                },
                {
                  title: 'Autonomous Goal',
                  prompt: '/goal Run the test suite and summarize any warnings or issues',
                },
              ].map((sample) => (
                <button
                  key={sample.title}
                  type="button"
                  onClick={() => submitPromptText(sample.prompt)}
                  className="p-3 rounded-xl border border-gray-800/90 bg-gray-900/50 hover:bg-gray-800/70 hover:border-gray-700 transition-all group animate-fade-in"
                >
                  <div className="text-xs font-medium text-gray-200 group-hover:text-white flex items-center gap-1.5">
                    <MessageSquare className="w-3.5 h-3.5 text-blue-400 animate-pulse-subtle" />
                    {sample.title}
                  </div>
                  <div className="text-[11px] text-gray-400 mt-1 truncate font-mono">
                    {sample.prompt}
                  </div>
                </button>
              ))}
            </div>
          </div>
        )}

        {renderItems.map((item) => {
          if (item.kind === 'day-separator') {
            const label = formatMessageDayLabel(item.createdAt);
            return (
              <div
                key={item.id}
                role="separator"
                aria-label={label}
                className="max-w-4xl mx-auto flex items-center gap-3 py-1 text-[11px] text-gray-500 select-none"
              >
                <span className="h-px flex-1 bg-gray-800" />
                <time dateTime={item.createdAt} className="whitespace-nowrap">
                  {label}
                </time>
                <span className="h-px flex-1 bg-gray-800" />
              </div>
            );
          }

          if (item.kind === 'activity') {
            return (
              <AssistantActivityGroup
                key={item.id}
                steps={item.steps}
                toolResultsMap={toolResultsMap}
                isLive={item.isLive}
                createdAt={
                  item.steps[item.steps.length - 1]?.created_at ??
                  (item.isLive ? stepStartedAt ?? undefined : undefined)
                }
                elapsedSec={item.isLive ? stepElapsedSec : 0}
                liveThinking={item.isLive ? streamingReasoning : ''}
                showInlineThinking={showInlineThinking}
                compact={compactMode}
                onPreviewArtifact={(title, content, language) =>
                  setActiveArtifact({ title, content, language }, 'artifacts')
                }
              />
            );
          }

          if (item.kind === 'user') {
            const { message } = item;
            return (
              <div
                key={message.id}
                className="flex flex-col items-end max-w-4xl mx-auto group animate-fade-in"
              >
                <MessageMeta
                  speaker={chatDisplayName}
                  createdAt={message.created_at}
                  align="right"
                />
                <div className="rounded-2xl px-4 py-2.5 text-[14px] min-w-0 select-text bg-[#272a36]/90 border border-white/10 text-gray-100 max-w-[80%] shadow-sm">
                  <div className="flex flex-col gap-2">
                    {message.images?.map((img, i) => (
                      <img
                        key={i}
                        src={img}
                        alt={`attached image ${i + 1}`}
                        className="max-h-48 max-w-[200px] rounded-lg object-cover border border-white/10"
                      />
                    ))}
                    <p className="whitespace-pre-wrap break-words leading-relaxed">
                      {message.content}
                    </p>
                  </div>
                </div>
                <div className="flex items-center gap-2 mt-1 text-[11px] text-gray-500 opacity-0 group-hover:opacity-100 transition-opacity">
                  <button
                    type="button"
                    onClick={() => handleCopyMessage(message.id, message.content)}
                    className="flex items-center gap-1 px-1.5 py-0.5 rounded hover:bg-white/5 hover:text-gray-200 transition-colors"
                    aria-label="Copy message"
                    title="Copy message"
                  >
                    {copiedMsgId === message.id ? (
                      <Check className="w-3 h-3 text-emerald-400" />
                    ) : (
                      <Copy className="w-3 h-3" />
                    )}
                    <span>{copiedMsgId === message.id ? 'Copied' : 'Copy'}</span>
                  </button>
                  {isFailedTurn(activeConversation?.messages ?? [], isStreaming) &&
                    activeConversation?.messages[activeConversation.messages.length - 1]?.id === message.id && (
                      <button
                        type="button"
                        onClick={() =>
                          retryLastPrompt(
                            activeConversationId || undefined,
                            activeProviderId || undefined,
                            selectedModel || undefined,
                            activeConversation?.workspace_path || activeWorkspace
                          )
                        }
                        className="flex items-center gap-1 px-1.5 py-0.5 rounded hover:bg-white/5 hover:text-gray-200 transition-colors"
                        aria-label="Retry prompt"
                        title="Retry prompt"
                      >
                        <RotateCcw className="w-3 h-3" />
                        <span>Retry</span>
                      </button>
                    )}
                </div>
              </div>
            );
          }

          const { message, isLastAssistant, thinking, body } = item;
          return (
            <div
              key={message.id}
              className="max-w-4xl mx-auto group animate-fade-in"
            >
              <MessageMeta speaker="Assistant" createdAt={message.created_at} />
              {thinking && showInlineThinking && <ThinkingBlock content={thinking} />}
              {body && (
                <div className="text-[14px] leading-relaxed text-gray-200 select-text">
                  <MarkdownRenderer content={body} />
                </div>
              )}

              {/* Subtle hover-only action toolbar */}
              <div className="flex items-center gap-2 mt-2 text-[11px] text-gray-500 opacity-0 group-hover:opacity-100 transition-opacity">
                <button
                  type="button"
                  onClick={() => handleCopyMessage(message.id, body || message.content)}
                  className="flex items-center gap-1 px-1.5 py-0.5 rounded hover:bg-white/5 hover:text-gray-200 transition-colors"
                  aria-label="Copy message"
                  title="Copy message"
                >
                  {copiedMsgId === message.id ? (
                    <Check className="w-3 h-3 text-emerald-400" />
                  ) : (
                    <Copy className="w-3 h-3" />
                  )}
                  <span>{copiedMsgId === message.id ? 'Copied' : 'Copy'}</span>
                </button>
                {isLastAssistant && !isStreaming && (
                  <button
                    type="button"
                    onClick={() =>
                      regenerateLastResponse(
                        activeConversationId || undefined,
                        activeProviderId || undefined,
                        selectedModel || undefined,
                        activeConversation?.workspace_path || activeWorkspace
                      )
                    }
                    className="flex items-center gap-1 px-1.5 py-0.5 rounded hover:bg-white/5 hover:text-gray-200 transition-colors"
                    aria-label="Regenerate response"
                    title="Regenerate response"
                  >
                    <RotateCcw className="w-3 h-3" />
                    <span>Retry</span>
                  </button>
                )}
              </div>
            </div>
          );
        })}

        {/* Live streaming assistant preview (when not already in activeConversation.messages) */}
        {isStreaming &&
          (() => {
            const lastMsg =
              activeConversation?.messages[activeConversation.messages.length - 1];
            const hasLiveActivity = renderItems.some(
              (it) => it.kind === 'activity' && it.isLive
            );
            const alreadyInMessages = Boolean(
              streamingMessageId &&
                activeConversation?.messages.some((m) => m.id === streamingMessageId)
            );
            const showPreview =
              !alreadyInMessages &&
              (!lastMsg ||
                lastMsg.role !== 'assistant' ||
                (lastMsg.tool_calls?.length || 0) > 0);
            if (!showPreview) return null;

            const { thinking, body } = extractThinkBlocks(
              streamingContent,
              streamingReasoning
            );
            if (!thinking && !body) {
              if (hasLiveActivity) return null;
              return (
                <div className="max-w-4xl mx-auto animate-fade-in">
                  <MessageMeta speaker="Assistant" createdAt={stepStartedAt ?? undefined} />
                  <div className="inline-flex items-center gap-2 py-1 text-[13px] text-gray-400">
                    <span className="animate-pulse">Thinking</span>
                    {stepElapsedSec > 0 && (
                      <span className="text-xs text-gray-500 tabular-nums">
                        {stepElapsedSec}s
                      </span>
                    )}
                    <ChevronRight className="w-3.5 h-3.5 text-gray-500" />
                  </div>
                </div>
              );
            }
            return (
              <div className="max-w-4xl mx-auto animate-fade-in">
                {thinking && !hasLiveActivity && (
                  <AssistantActivityGroup
                    steps={[]}
                    toolResultsMap={toolResultsMap}
                    isLive={!body}
                    createdAt={stepStartedAt ?? undefined}
                    elapsedSec={!body ? stepElapsedSec : 0}
                    liveThinking={thinking}
                    showInlineThinking={showInlineThinking}
                compact={compactMode}
                    onPreviewArtifact={(title, content, language) =>
                      setActiveArtifact({ title, content, language }, 'artifacts')
                    }
                  />
                )}
                {body && (
                  <>
                    {(!showInlineThinking || !thinking || hasLiveActivity) && (
                      <MessageMeta speaker="Assistant" createdAt={stepStartedAt ?? undefined} />
                    )}
                    <div className="text-[14px] leading-relaxed text-gray-200 select-text">
                      <MarkdownRenderer content={body} />
                    </div>
                  </>
                )}
              </div>
            );
          })()}

        {/* Pending Interactive Questions */}
        {visiblePendingQuestions.map((q) => (
          <div key={q.question_id} className="max-w-4xl mx-auto animate-fade-in">
            <AskQuestionWidget
              item={q}
              onSubmit={(answers) => answerQuestion(q.question_id, answers)}
            />
          </div>
        ))}

        {/* Pending Command Approvals */}
        {visiblePendingApprovals.map((a, index) => (
          <div key={a.approval_id} className="max-w-4xl mx-auto animate-fade-in">
            <CommandApprovalWidget
              item={a}
              position={`${index + 1} of ${visiblePendingApprovals.length}`}
              onDecision={(ok) => approveCommand(a.approval_id, ok)}
              onAlwaysAllow={async (pattern) => {
                await approveCommand(a.approval_id, true, pattern);
                void fetchConfig();
              }}
            />
          </div>
        ))}

        {/* Pending Implementation Plan Reviews */}
        {visiblePendingPlanReviews.map((pr) => (
          <div key={pr.review_id} className="max-w-4xl mx-auto animate-fade-in">
            <PlanReviewWidget
              item={pr}
              onOpenArtifact={() =>
                setActiveArtifact({
                  title: pr.path.split('/').pop() || 'plan.md',
                  path: pr.path,
                  content: pr.content,
                  language: 'markdown',
                }, 'artifacts')
              }
              onDecision={(approved, fb) => submitPlanReview(pr.review_id, approved, fb)}
            />
          </div>
        ))}

        <div ref={bottomRef} />
      </div>

      {/* Floating Scroll-to-Bottom Button */}
      {showScrollButton && (
        <button
          type="button"
          onClick={() => scrollToBottom('smooth')}
          className="absolute bottom-28 right-6 z-20 flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-gray-800/95 hover:bg-gray-700 border border-gray-700 text-xs text-gray-200 shadow-lg transition-all animate-fade-in"
          aria-label="Scroll to bottom"
        >
          <ArrowDown className="w-3.5 h-3.5 text-blue-400 animate-pulse-subtle" />
          <span>Jump to bottom</span>
        </button>
      )}

      {/* Composer Input Area */}
      <div ref={composerRowRef} className="border-t border-gray-800/80 bg-[#0d121c] p-3 sm:p-4">
        {(() => {
          const msgChars = (activeConversation?.messages || []).reduce((acc, m) => {
            const tcChars = (m.tool_calls || []).reduce((tAcc, c) => tAcc + JSON.stringify(c).length, 0);
            return acc + (m.content?.length || 0) + tcChars + 32;
          }, 0);
          const fallbackCtxTokens = Math.round(msgChars / 3);
          const ctxTokens =
            telemetry.contextTokens > 0 && isStreaming
              ? telemetry.contextTokens
              : Math.max(fallbackCtxTokens, telemetry.contextTokens > 0 && activeConversation?.messages.length ? telemetry.contextTokens : 0);
          const selectedModelObj = activeProvider?.models.find((m) => m.id === selectedModel);
          const providerWindow = selectedModelObj?.context_length;
          const configuredWindow =
            config.llm?.context_length || INHERITED_CONTEXT_FALLBACK;
          const configuredPct = Math.min(
            100,
            Math.round((ctxTokens / Math.max(1, configuredWindow)) * 100)
          );
          const inheritsModelSettings = config.llm?.inherit_model_settings ?? true;
          const inheritedWindow =
            providerWindow || telemetry.contextLimit || INHERITED_CONTEXT_FALLBACK;
          // The agent reserves headroom inside an inherited window, so the gauge
          // must show the same reduced cap it actually compacts against.
          const appWindow = inheritsModelSettings
            ? Math.max(
                1,
                Math.floor(
                  (inheritedWindow * INHERITED_CONTEXT_HEADROOM_PERCENT) / 100
                )
              )
            : configuredWindow;
          const appPct = Math.min(100, Math.round((ctxTokens / Math.max(1, appWindow)) * 100));
          const providerPct = providerWindow
            ? Math.min(100, Math.round((ctxTokens / providerWindow) * 100))
            : null;
          const ctxColor =
            appPct >= 80 ? '#f87171' : appPct >= 60 ? '#fbbf24' : '#34d399';
          const formatK = (n: number) =>
            n >= 1000 ? `${Math.round(n / 1000)}k` : `${n}`;
          const formatLimitK = (n: number) =>
            n >= 1000 ? `${Math.round(n / 1024)}K` : `${n}`;
          const arcRadius = 26;
          const arcCirc = 2 * Math.PI * arcRadius;
          const arcSpan = arcCirc * 0.75; // 270-degree open arc
          const arcFilled = arcSpan * (appPct / 100);

          const mState = isStreaming
            ? telemetry.modelState && telemetry.modelState !== 'ready'
              ? telemetry.modelState
              : streamingReasoning && !streamingContent
                ? 'thinking'
                : 'generating'
            : 'ready';
          const stateBadge =
            mState === 'thinking'
              ? { label: 'Thinking', cls: 'bg-amber-500/15 text-amber-300 border-amber-500/30', dot: 'bg-amber-400 animate-pulse', bar: 'bg-amber-400' }
              : mState === 'generating'
                ? { label: 'Generating', cls: 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30', dot: 'bg-emerald-400 animate-pulse', bar: 'bg-emerald-400' }
                : mState === 'tooling'
                  ? { label: 'Tooling', cls: 'bg-indigo-500/15 text-indigo-300 border-indigo-500/30', dot: 'bg-indigo-400 animate-pulse', bar: 'bg-indigo-400' }
                  : { label: 'Ready', cls: 'bg-emerald-500/10 text-emerald-400 border-emerald-500/25', dot: 'bg-emerald-400', bar: 'bg-emerald-500/50' };

          return (
            <div className="space-y-2 max-w-[1440px] mx-auto">
              {!showSideGauges && (
                <div className="flex items-center justify-between gap-2 px-2.5 py-1 rounded-lg bg-gray-950/90 border border-gray-800 text-[11px]">
                  <div className="flex items-center gap-2">
                    <span className="text-gray-400 font-medium">Model state</span>
                    <span
                      className={cn(
                        'inline-flex items-center gap-1 px-1.5 py-0.5 rounded-full text-[10px] font-medium border',
                        stateBadge.cls
                      )}
                    >
                      <span className={cn('w-1.5 h-1.5 rounded-full', stateBadge.dot)} />
                      {stateBadge.label}
                    </span>
                    <span className="font-mono text-gray-300">
                      {telemetry.tokensPerSec > 0 ? `${telemetry.tokensPerSec.toFixed(1)} tok/s` : '— tok/s'}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5 font-mono text-gray-300">
                    <span className="text-gray-400">Context fill</span>
                    <span style={{ color: ctxColor }} className="font-semibold">
                      {appPct}%
                    </span>
                    <span
                      className="text-gray-500"
                      title={`Estimated/observed prompt usage: ${ctxTokens} tokens. Effective app window: ${appWindow} tokens (80% of the inherited window; the rest is reserved headroom). Configured window: ${configuredWindow} tokens. Provider-reported window: ${providerWindow ?? 'unavailable'} tokens.`}
                    >
                      {formatK(ctxTokens)} used · app {formatLimitK(appWindow)} ({appPct}%) ·
                      {' provider '}
                      {providerWindow
                        ? `${formatLimitK(providerWindow)} (${providerPct}%)`
                        : `unreported (using ${formatLimitK(Math.floor((telemetry.contextLimit || INHERITED_CONTEXT_FALLBACK) * INHERITED_CONTEXT_HEADROOM_PERCENT / 100))} fallback)`}
                      {' · configured '}
                      {formatLimitK(configuredWindow)} ({configuredPct}%)
                    </span>
                  </div>
                </div>
              )}
              <div className="flex items-stretch justify-center gap-3">
              {/* Left: Model State & Token Speed Card */}
              {showSideGauges && (
              <div
                aria-label="Model state and speed"
                className="flex flex-col justify-between w-48 flex-shrink-0 rounded-xl bg-gray-950/90 border border-gray-800 p-3 animate-fade-in"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[11px] font-semibold text-gray-200">Model state</span>
                  <span
                    className={cn(
                      'inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10px] font-medium border',
                      stateBadge.cls
                    )}
                  >
                    <span className={cn('w-1.5 h-1.5 rounded-full', stateBadge.dot)} />
                    {stateBadge.label}
                  </span>
                </div>
                <div className="space-y-1.5">
                  <TokenSpeedHistory
                    history={
                      tokenSpeedHistoryByConversation[activeConversationId || ''] || []
                    }
                    currentSpeed={telemetry.tokensPerSec}
                    isStreaming={isStreaming}
                  />
                  <div className="flex items-baseline justify-between text-[11px] text-gray-400">
                    <span>{formatK(telemetry.tokensGenerated)} tok</span>
                  </div>
                  <div className="h-1.5 w-full rounded-full bg-gray-800/90 overflow-hidden">
                    <div
                      className={cn(
                        'h-full rounded-full transition-all duration-300',
                        stateBadge.bar,
                        isStreaming ? 'w-3/4 animate-pulse' : 'w-1/4'
                      )}
                    />
                  </div>
                </div>
              </div>
              )}

              {/* Center: Composer */}
              <div className="flex-1 min-w-0 max-w-4xl relative">
          {/* Slash Command Picker */}
          {showSlashPicker && slashItems.length > 0 && (
            <div
              role="listbox"
              aria-label="Slash commands"
              className="absolute bottom-full left-0 mb-2 w-80 sm:w-96 max-h-60 overflow-y-auto bg-[#111827] border border-gray-700/80 rounded-xl shadow-2xl p-1.5 z-30 animate-fade-in"
            >
              {slashItems.map((item, idx) => (
                <button
                  key={item.cmd}
                  type="button"
                  role="option"
                  aria-selected={idx === slashIndex}
                  onClick={() => {
                    setInput(`${item.cmd} `);
                    setShowSlashPicker(false);
                    textareaRef.current?.focus();
                  }}
                  className={cn(
                    'w-full text-left px-3 py-2 rounded-lg flex items-center justify-between gap-2 transition-colors',
                    idx === slashIndex ? 'bg-blue-600/20 text-white' : 'hover:bg-gray-800'
                  )}
                >
                  <span className="font-mono text-xs text-blue-400 font-medium">
                    {item.cmd}
                  </span>
                  <span className="text-xs text-gray-400 truncate">{item.desc}</span>
                </button>
              ))}
            </div>
          )}

          {/* @ Categorized Context Mention Picker */}
          {showFilePicker && matchingMentions.length > 0 && (
            <div
              role="listbox"
              aria-label="Workspace files"
              className="absolute bottom-full left-0 mb-2 w-80 sm:w-[420px] max-h-60 overflow-y-auto bg-[#111827] border border-gray-700/80 rounded-xl shadow-2xl p-1.5 z-30 animate-fade-in"
            >
              <div className="px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider text-gray-400">
                Attach @ Context (Files, Folders, Conversations, Rules, MCP)
              </div>
              {matchingMentions.map((item, idx) => (
                <button
                  key={`${item.category}:${item.value}`}
                  type="button"
                  role="option"
                  aria-selected={idx === Math.min(mentionSel, matchingMentions.length - 1)}
                  onMouseEnter={() => setMentionSel(idx)}
                  onClick={() => insertFileMention(item)}
                  className={`w-full text-left px-2.5 py-1.5 rounded-lg hover:bg-gray-800 flex items-center gap-2 text-xs text-gray-200 ${idx === Math.min(mentionSel, matchingMentions.length - 1) ? 'bg-gray-800' : ''}`}
                >
                  <span className="px-1.5 py-0.5 text-[10px] rounded bg-gray-800 text-indigo-300 border border-gray-700 flex-shrink-0">
                    {item.category}
                  </span>
                  <span className="truncate font-mono">{item.label}</span>
                  <span className="text-[11px] text-gray-500 truncate ml-auto">
                    {item.sub}
                  </span>
                </button>
              ))}
            </div>
          )}

          {otherConversationApprovals.length > 0 && (() => {
            const firstOther = otherConversationApprovals[0];
            const targetConvExists = conversations.some(
              (c) => c.id === firstOther.conversation_id
            );
            return (
              <div className="mb-2 px-3 py-2 rounded-xl border border-amber-500/40 bg-amber-950/30 flex items-center justify-between gap-3 text-xs animate-fade-in">
                <div className="flex items-center gap-2 min-w-0">
                  <ShieldAlert className="w-4 h-4 text-amber-300 flex-shrink-0" />
                  <span className="text-amber-200 font-medium flex-shrink-0">
                    {otherConversationApprovals.length === 1
                      ? 'Pending approval in another chat:'
                      : `${otherConversationApprovals.length} pending approvals in other chats:`}
                  </span>
                  <code className="text-amber-100/90 font-mono truncate">
                    {firstOther.command}
                  </code>
                </div>
                <div className="flex items-center gap-1.5 flex-shrink-0">
                  {targetConvExists && (
                    <button
                      type="button"
                      onClick={() => setActiveConversation(firstOther.conversation_id)}
                      className="px-2 py-1 rounded bg-gray-800 hover:bg-gray-700 text-gray-200 transition-colors"
                    >
                      View
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => void approveCommand(firstOther.approval_id, true)}
                    className="px-2 py-1 rounded bg-emerald-600 hover:bg-emerald-500 text-white font-medium transition-colors"
                  >
                    Approve
                  </button>
                  <button
                    type="button"
                    onClick={() => void approveCommand(firstOther.approval_id, false)}
                    className="px-2 py-1 rounded bg-red-600/80 hover:bg-red-500 text-white font-medium transition-colors"
                  >
                    Deny
                  </button>
                </div>
              </div>
            );
          })()}

          <input
            ref={fileInputRef}
            type="file"
            multiple
            className="hidden"
            aria-label="Upload files or images"
            onChange={(e) => handleFilesAttached(e.target.files)}
          />

          <form
            ref={composerFormRef}
            onSubmit={handleSendMessage}
            onDragOver={(e) => {
              e.preventDefault();
              setDragActive(true);
            }}
            onDragLeave={(e) => {
              e.preventDefault();
              setDragActive(false);
            }}
            onDrop={(e) => {
              e.preventDefault();
              setDragActive(false);
              const treePath = e.dataTransfer?.getData('application/x-supergravity-path');
              if (treePath) {
                setInput(`${input}${input && !/\s$/.test(input) ? ' ' : ''}@${treePath} `);
                textareaRef.current?.focus();
                return;
              }
              if (!isLinux()) handleFilesAttached(e.dataTransfer?.files || null);
            }}
            className={cn(
              'flex flex-col gap-2 bg-gray-950/90 border border-gray-800 rounded-xl p-3 focus-within:border-blue-500/70 transition-colors shadow-inner',
              dragActive && 'border-blue-500/70 bg-blue-500/5'
            )}
          >
            {activeConversationId &&
              (pendingReferencesByConversation[activeConversationId]?.length ?? 0) > 0 && (
                <div className="flex flex-wrap gap-1.5 pb-1">
                  {pendingReferencesByConversation[activeConversationId].map((ref) => (
                    <div
                      key={ref.conversation_id}
                      className="flex items-center gap-1.5 px-2 py-1 rounded-lg bg-emerald-950/50 border border-emerald-700/60 text-xs text-emerald-200 animate-fade-in"
                    >
                      <MessageSquareQuote className="w-3 h-3 text-emerald-400" />
                      <span className="truncate max-w-[200px]">{ref.title}</span>
                      <button
                        type="button"
                        onClick={() =>
                          removeReferencedConversation(activeConversationId, ref.conversation_id)
                        }
                        className="text-emerald-400/70 hover:text-red-400"
                        aria-label={`Remove referenced conversation ${ref.title}`}
                      >
                        <X className="w-3 h-3" />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            {attachments.length > 0 && (
              <div className="flex flex-wrap gap-1.5 pb-1">
                {attachments.map((att, idx) => (
                  <div
                    key={`${att.name}-${idx}`}
                    className="flex items-center gap-1.5 px-2 py-1 rounded-lg bg-gray-900 border border-gray-700 text-xs text-gray-200 animate-fade-in"
                  >
                    <Paperclip className="w-3 h-3 text-blue-400" />
                    <span className="truncate max-w-[160px]">{att.name}</span>
                    <button
                      type="button"
                      onClick={() =>
                        setAttachments((prev) => prev.filter((_, i) => i !== idx))
                      }
                      className="text-gray-500 hover:text-red-400"
                      aria-label={`Remove attachment ${att.name}`}
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </div>
                ))}
              </div>
            )}
            <textarea
              ref={textareaRef}
              id="chat-composer"
              value={input}
              onChange={(e) => handleInputChange(e.target.value)}
              onPaste={(e) => {
                if (e.clipboardData?.files && e.clipboardData.files.length > 0) {
                  handleFilesAttached(e.clipboardData.files);
                }
              }}
              onKeyDown={(e) => {
                if (showFilePicker && matchingMentions.length > 0) {
                  const n = matchingMentions.length;
                  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                    e.preventDefault();
                    setMentionSel((prev) => (prev + (e.key === 'ArrowDown' ? 1 : n - 1)) % n);
                    return;
                  }
                  if ((e.key === 'Enter' && !e.shiftKey) || e.key === 'Tab') {
                    e.preventDefault();
                    insertFileMention(matchingMentions[Math.min(mentionSel, n - 1)]);
                    return;
                  }
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    setShowFilePicker(false);
                    return;
                  }
                }
                if (showSlashPicker && slashItems.length > 0) {
                  if (e.key === 'ArrowDown') {
                    e.preventDefault();
                    setSlashIndex((prev) => (prev + 1) % slashItems.length);
                    return;
                  }
                  if (e.key === 'ArrowUp') {
                    e.preventDefault();
                    setSlashIndex(
                      (prev) => (prev - 1 + slashItems.length) % slashItems.length
                    );
                    return;
                  }
                  if (e.key === 'Tab') {
                    e.preventDefault();
                    const picked = slashItems[slashIndex];
                    if (picked) {
                      setInput(`${picked.cmd} `);
                      setShowSlashPicker(false);
                    }
                    return;
                  }
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    setShowSlashPicker(false);
                    return;
                  }
                }
                if (
                  shouldBlurComposerForApprovalEscape(
                    e.key,
                    showSlashPicker,
                    visiblePendingApprovals.length
                  )
                ) {
                  e.preventDefault();
                  e.currentTarget.blur();
                  return;
                }
                if (
                  !showSlashPicker &&
                  !e.shiftKey && !e.altKey && !e.metaKey && !e.ctrlKey &&
                  (e.key === 'ArrowUp' || e.key === 'ArrowDown')
                ) {
                  const el = e.currentTarget;
                  const onEdge =
                    e.key === 'ArrowUp'
                      ? !el.value.slice(0, el.selectionStart).includes('\n')
                      : !el.value.slice(el.selectionEnd).includes('\n');
                  if (onEdge && (e.key === 'ArrowUp' || historyIndex >= 0)) {
                    const prompts = userPrompts(activeConversation?.messages ?? []);
                    const next = stepHistory(prompts, historyIndex, e.key);
                    if (next !== historyIndex) {
                      e.preventDefault();
                      if (historyIndex === -1) historyDraft.current = el.value;
                      setHistoryIndex(next);
                      setInput(next === -1 ? historyDraft.current : prompts[next]);
                      return;
                    }
                  }
                }
                if (e.key === 'Enter' && !e.shiftKey) {
                  e.preventDefault();
                  handleSendMessage(e);
                }
              }}
              rows={2}
              placeholder="Ask anything, type / for /plan, /compact, /goal, or @ to reference files..."
              className="w-full bg-transparent text-sm text-white placeholder-gray-500 resize-none focus:outline-none leading-relaxed"
            />
            <div className="flex items-center justify-between pt-1.5 border-t border-gray-800/80 gap-2 flex-wrap">
              {/* Provider & Model Selectors */}
              <div className="flex items-center gap-2 min-w-0 flex-wrap">
                <Zap className="w-3.5 h-3.5 text-purple-400 flex-shrink-0" />
                {providers.length > 1 && (
                  <select
                    aria-label="Active LLM Provider"
                    value={activeProviderId || ''}
                    onChange={(e) => setActiveProvider(e.target.value)}
                    style={{ colorScheme: 'dark' }}
                    className="appearance-none bg-gray-900 border border-gray-800 rounded-md px-2 py-1 text-xs text-gray-300 focus:outline-none focus:border-blue-500 truncate max-w-[140px]"
                  >
                    {providers.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                  </select>
                )}
                <select
                  aria-label="Active LLM Model"
                  value={selectedModel}
                  onChange={(e) => setSelectedModel(e.target.value)}
                  style={{ colorScheme: 'dark' }}
                  className="appearance-none bg-gray-900 border border-gray-800 rounded-md px-2.5 py-1 text-xs text-gray-200 focus:outline-none focus:border-blue-500 truncate max-w-[240px]"
                >
                  {models.length === 0 ? (
                    <option value="">Default Model</option>
                  ) : (
                    models.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.name || m.id}
                      </option>
                    ))
                  )}
                </select>
                {activeConversationId &&
                  models.find((m) => m.id === selectedModel)?.supports_reasoning && (
                    <select
                      aria-label="Thinking level"
                      value={activeConversation?.reasoning_effort ?? ''}
                      onChange={(e) =>
                        setConversationReasoningEffort(
                          activeConversationId,
                          (e.target.value || null) as 'low' | 'medium' | 'high' | null
                        )
                      }
                      style={{ colorScheme: 'dark' }}
                      className="appearance-none bg-gray-900 border border-gray-800 rounded-md px-2 py-1 text-xs text-gray-300 focus:outline-none focus:border-blue-500"
                      title="Thinking level for this conversation"
                    >
                      <option value="">Default</option>
                      <option value="low">Low</option>
                      <option value="medium">Medium</option>
                      <option value="high">High</option>
                    </select>
                  )}
                {activeProviderId && (
                  <button
                    type="button"
                    disabled={refreshingModels}
                    onClick={async () => {
                      setRefreshingModels(true);
                      try {
                        const refreshed = await refreshProviderModels(activeProviderId);
                        if (
                          refreshed.length > 0 &&
                          selectedModel &&
                          !refreshed.some((m) => m.id === selectedModel)
                        ) {
                          setSelectedModel('');
                        }
                      } finally {
                        setRefreshingModels(false);
                      }
                    }}
                    className="p-1 text-gray-400 hover:text-white rounded hover:bg-gray-800 disabled:opacity-50"
                    aria-label="Refresh model list"
                    title="Refresh model list from active provider"
                  >
                    <RefreshCw className={cn('w-3.5 h-3.5', refreshingModels && 'animate-spin')} />
                  </button>
                )}

                {/* Worktree Mode Selector (Local vs New Worktree, hidden in Knowledge Work layout) */}
                {activeProject && !isKnowledgeWorkLayout && (
                  <div className="flex items-center gap-1 bg-gray-900 border border-indigo-500/30 rounded-md px-2 py-1">
                    <GitBranch className="w-3 h-3 text-indigo-400 flex-shrink-0" />
                    <select
                      aria-label="Worktree Mode"
                      value={currentWorktreeMode}
                      onChange={async (e) => {
                        const nextMode = e.target.value as 'local' | 'new_worktree';
                        setActiveWorktreeMode(nextMode);
                        if (activeConversationId) {
                          await moveConversationToProject(
                            activeConversationId,
                            activeProject.id,
                            activeConversation?.workspace_path ||
                              activeProject.folders?.[0]?.path ||
                              activeWorkspace,
                            nextMode
                          );
                        }
                      }}
                      style={{ colorScheme: 'dark' }}
                      className="appearance-none bg-transparent text-xs text-indigo-200 focus:outline-none"
                      title="Worktree selector: Local mode vs New worktree mode"
                    >
                      <option value="local">Local Mode ({activeProject.folders.length}f)</option>
                      <option value="new_worktree">New Worktree Mode (Isolated)</option>
                    </select>
                  </div>
                )}
              </div>

              <div className="flex items-center gap-2 flex-shrink-0">
                <button
                  type="button"
                  onClick={() => fileInputRef.current?.click()}
                  className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded-lg transition-colors"
                  aria-label="Attach File or Image"
                  title="Attach file or image (or drag-and-drop / paste)"
                >
                  <Paperclip className="w-3.5 h-3.5" />
                </button>
                {isStopping ? (
                  <button
                    type="button"
                    disabled
                    className="flex items-center gap-1.5 px-3 py-1.5 bg-red-700/70 text-white/90 text-xs font-medium rounded-lg cursor-wait"
                  >
                    <Square className="w-3 h-3 fill-current animate-pulse" />
                    Stopping…
                  </button>
                ) : isStreaming || activeTaskId ? (
                  <div className="flex items-center gap-1.5">
                    {(input.trim() || attachments.length > 0) && (
                      <button
                        type="submit"
                        title="Send a live steering message without stopping the running agent"
                        className="flex items-center gap-1.5 px-3 py-1.5 bg-blue-600 hover:bg-blue-500 text-white text-xs font-medium rounded-lg transition-colors"
                      >
                        <Send className="w-3.5 h-3.5" />
                        Steer
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => void stopActiveConversation(activeConversationId)}
                      className="flex items-center gap-1.5 px-3 py-1.5 bg-red-600/85 hover:bg-red-500 text-white text-xs font-medium rounded-lg transition-colors"
                    >
                      <Square className="w-3 h-3 fill-current" />
                      Stop
                    </button>
                  </div>
                ) : (
                  <button
                    type="submit"
                    disabled={!input.trim() && attachments.length === 0}
                    className="flex items-center gap-1.5 px-3.5 py-1.5 bg-blue-600 hover:bg-blue-500 disabled:opacity-40 text-white text-xs font-medium rounded-lg transition-colors"
                  >
                    <Send className="w-3.5 h-3.5" />
                    Send
                  </button>
                )}
              </div>
            </div>
          </form>
              </div>

              {/* Right: Context Fill Circular Gauge Card */}
              {showSideGauges && (
              <div
                aria-label="Context fill gauge"
                className="flex flex-col items-center justify-between w-36 flex-shrink-0 rounded-xl bg-gray-950/90 border border-gray-800 p-2.5 animate-fade-in"
              >
                <span className="text-[11px] font-semibold text-gray-200 self-start">
                  Context fill
                </span>
                <div className="relative w-16 h-16 flex items-center justify-center">
                  <svg className="w-16 h-16 rotate-[135deg]" viewBox="0 0 64 64">
                    <circle
                      cx="32"
                      cy="32"
                      r={arcRadius}
                      fill="none"
                      stroke="#1f2937"
                      strokeWidth="5.5"
                      strokeLinecap="round"
                      strokeDasharray={`${arcSpan} ${arcCirc}`}
                    />
                    <circle
                      cx="32"
                      cy="32"
                      r={arcRadius}
                      fill="none"
                      stroke={ctxColor}
                      strokeWidth="5.5"
                      strokeLinecap="round"
                      strokeDasharray={`${arcFilled} ${arcCirc}`}
                      className="transition-all duration-300"
                    />
                  </svg>
                  <div className="absolute inset-0 flex flex-col items-center justify-center pt-1">
                    <span className="text-sm font-bold text-white leading-none">{appPct}%</span>
                  </div>
                </div>
                <span
                  className="text-[10px] text-gray-400 font-mono"
                  title={`Effective app window: ${appWindow} tokens. Configured window: ${configuredWindow} tokens. Provider-reported window: ${providerWindow ?? 'unavailable'} tokens.`}
                >
                  {formatK(ctxTokens)} used · app {formatLimitK(appWindow)} ({appPct}%) ·
                  {' provider '}
                  {providerWindow
                    ? `${formatLimitK(providerWindow)} (${providerPct}%)`
                    : 'unknown'}{' '}
                  · configured {formatLimitK(configuredWindow)} ({configuredPct}%)
                </span>
              </div>
              )}
              </div>
            </div>
          );
        })()}
      </div>
    </main>
  );
}
