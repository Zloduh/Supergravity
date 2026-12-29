import { create } from 'zustand';
import type {
  AgentTask,
  Conversation,
  ConversationMessage,
  PendingApproval,
  PendingPlanReview,
  PendingQuestion,
} from '../types/agent';
import type { WorktreeMode } from '../types/config';
import * as agentIpc from '../ipc/agent';
import { formatTauriError, isTauri } from '../utils/tauri';
import { useAppStore } from './appStore';
import { useTerminalStore } from './terminalStore';
import { useBrowserStore } from './browserStore';
import {
  appendThinkingBubble,
  dismissThinkingBubble as removeThinkingBubble,
  type ThinkingBubble,
} from '../utils/thinkingBubbles';

const DEFAULT_CONTEXT_LIMIT = 262144;
const STREAM_DELTA_BATCH_MS = 50;
const TOKEN_SPEED_HISTORY_LIMIT = 12;

export type {
  AgentTask,
  Conversation,
  ConversationMessage,
  PendingApproval,
  PendingPlanReview,
  PendingQuestion,
};

interface ConversationState {
  conversations: Conversation[];
  activeConversationId: string | null;
  activeConversation: Conversation | null;
  activeWorktreeMode: WorktreeMode;
  tasks: AgentTask[];
  activeTaskId: string | null;
  streamingContent: string;
  streamingReasoning: string;
  streamingMessageId: string | null;
  isStreaming: boolean;
  isStopping: boolean;
  pendingQuestions: PendingQuestion[];
  pendingApprovals: PendingApproval[];
  pendingPlanReviews: PendingPlanReview[];
  thinkingBubbles: ThinkingBubble[];
  telemetry: {
    modelState: 'ready' | 'thinking' | 'generating' | 'tooling' | string;
    tokensGenerated: number;
    tokensPerSec: number;
    contextTokens: number;
    contextLimit: number;
  };
  tokenSpeedHistoryByConversation: Record<string, number[]>;
  pendingReferencesByConversation: Record<
    string,
    Array<{ conversation_id: string; title: string; excerpt?: string }>
  >;
  loading: boolean;
  error: string | null;

  initListeners: () => Promise<() => void>;
  fetchConversations: () => Promise<void>;
  setActiveWorktreeMode: (mode: WorktreeMode) => void;
  createConversation: (
    title?: string,
    systemPrompt?: string,
    workspacePath?: string,
    projectId?: string | null,
    worktreeMode?: WorktreeMode | null
  ) => Promise<Conversation | null>;
  moveConversationToProject: (
    conversationId: string,
    projectId: string | null,
    workspacePath?: string | null,
    worktreeMode?: WorktreeMode | null
  ) => Promise<Conversation | null>;
  renameConversation: (conversationId: string, title: string) => Promise<Conversation | null>;
  setConversationReasoningEffort: (
    conversationId: string,
    reasoningEffort: 'low' | 'medium' | 'high' | null
  ) => Promise<void>;
  addReferencedConversation: (
    targetConversationId: string,
    ref: { conversation_id: string; title: string; excerpt?: string }
  ) => void;
  removeReferencedConversation: (targetConversationId: string, refConversationId: string) => void;
  clearReferencedConversations: (targetConversationId: string) => void;
  deleteConversation: (conversationId: string) => Promise<void>;
  setActiveConversation: (conversationId: string | null) => void;
  sendMessage: (
    conversationId: string,
    content: string,
    providerId?: string,
    model?: string,
    workspacePath?: string,
    projectId?: string | null,
    worktreeMode?: WorktreeMode | null,
    images?: string[],
    referencedConversations?: Array<{ conversation_id: string; excerpt?: string | null }>,
    retry?: boolean
  ) => Promise<void>;
  regenerateLastResponse: (
    conversationId?: string,
    providerId?: string,
    model?: string,
    workspacePath?: string
  ) => Promise<void>;
  retryLastPrompt: (
    conversationId?: string,
    providerId?: string,
    model?: string,
    workspacePath?: string
  ) => Promise<void>;
  startAgentTask: (
    prompt: string,
    conversationId?: string,
    systemPrompt?: string,
    providerId?: string,
    model?: string,
    workspacePath?: string,
    projectId?: string | null,
    worktreeMode?: WorktreeMode | null
  ) => Promise<AgentTask | null>;
  cancelAgentTask: (taskId: string) => Promise<void>;
  stopActiveConversation: (conversationId?: string | null) => Promise<void>;
  answerQuestion: (questionId: string, answers: Record<string, string[]>) => Promise<void>;
  approveCommand: (
    approvalId: string,
    approved: boolean,
    alwaysAllowPattern?: string
  ) => Promise<void>;
  submitPlanReview: (reviewId: string, approved: boolean, feedback?: string) => Promise<void>;
  clearError: () => void;
  dismissThinkingBubble: (id: string) => void;
  clearThinkingBubbles: () => void;
}

const DEMO_CONVERSATION: Conversation = {
  id: 'welcome-local',
  title: 'Welcome to Supergravity',
  created_at: new Date().toISOString(),
  updated_at: new Date().toISOString(),
  messages: [
    {
      id: 'welcome-msg-1',
      role: 'assistant',
      reasoning_content:
        'Local-first agentic IDE initialized. Checking MCP servers, SKILL.md files, and configured LLM providers.',
      content:
        'Welcome to **Supergravity** — your local-first agentic AI IDE.\n\n- **LLM Providers**: Configure OpenAI-compatible endpoints in **Settings**.\n- **Skills & MCP**: Discovers `SKILL.md` files and `.mcp.json` servers automatically.\n- **Slash Commands**: Type `/plan`, `/compact`, or `/goal` in the chat bar below.',
      created_at: new Date().toISOString(),
    },
  ],
};

function upsertConversation(list: Conversation[], conv: Conversation): Conversation[] {
  const exists = list.some((c) => c.id === conv.id);
  return exists ? list.map((c) => (c.id === conv.id ? conv : c)) : [conv, ...list];
}

function upsertTask(list: AgentTask[], task: AgentTask): AgentTask[] {
  const exists = list.some((t) => t.id === task.id);
  return exists ? list.map((t) => (t.id === task.id ? task : t)) : [task, ...list];
}

function isTerminalTaskStatus(status: AgentTask['status']): boolean {
  return status === 'completed' || status === 'failed' || status === 'cancelled';
}

export function filterPendingForConversation<T extends { conversation_id: string }>(
  pending: readonly T[],
  conversationId: string | null
): T[] {
  return conversationId
    ? pending.filter((item) => item.conversation_id === conversationId)
    : [];
}

export const useConversationStore = create<ConversationState>((set, get) => {
  let creatingConversation = false;
  let listenerRefCount = 0;
  let listenerInitPromise: Promise<void> | null = null;
  let activeListenerCleanup: (() => void) | null = null;

  return {
    conversations: isTauri() ? [] : [DEMO_CONVERSATION],
    activeConversationId: isTauri() ? null : DEMO_CONVERSATION.id,
    activeConversation: isTauri() ? null : DEMO_CONVERSATION,
    activeWorktreeMode: 'local',
    tasks: [],
    activeTaskId: null,
    streamingContent: '',
    streamingReasoning: '',
    streamingMessageId: null,
    isStreaming: false,
    isStopping: false,
    pendingQuestions: [],
    pendingApprovals: [],
    pendingPlanReviews: [],
    thinkingBubbles: [],
    telemetry: {
      modelState: 'ready',
      tokensGenerated: 0,
      tokensPerSec: 0,
      contextTokens: 0,
      contextLimit: DEFAULT_CONTEXT_LIMIT,
    },
    tokenSpeedHistoryByConversation: {},
    pendingReferencesByConversation: {},
    loading: false,
    error: null,

    initListeners: async () => {
      if (!isTauri()) return () => {};
      listenerRefCount += 1;
      if (!listenerInitPromise) {
        listenerInitPromise = (async () => {

      let pendingStreamDelta: {
        conversationId: string;
        messageId: string | null;
        content: string[];
        reasoning: string[];
      } | null = null;
      let streamFlushTimer: ReturnType<typeof setTimeout> | null = null;

      const flushStreamDeltas = () => {
        if (streamFlushTimer !== null) {
          clearTimeout(streamFlushTimer);
          streamFlushTimer = null;
        }

        const pending = pendingStreamDelta;
        pendingStreamDelta = null;
        if (!pending || pending.conversationId !== get().activeConversationId) return;

        const contentDelta = pending.content.join('');
        const reasoningDelta = pending.reasoning.join('');
        set((state) => {
          const incomingId = pending.messageId;
          const bubbleId = incomingId ?? state.streamingMessageId ?? 'streaming-reasoning';
          const isNewMessage = Boolean(
            incomingId && state.streamingMessageId && state.streamingMessageId !== incomingId
          );
          return {
            isStreaming: true,
            streamingMessageId: incomingId ?? state.streamingMessageId,
            streamingContent:
              (isNewMessage ? '' : state.streamingContent) + contentDelta,
            streamingReasoning:
              (isNewMessage ? '' : state.streamingReasoning) + reasoningDelta,
            thinkingBubbles: reasoningDelta
              ? appendThinkingBubble(
                  state.thinkingBubbles,
                  bubbleId,
                  pending.conversationId,
                  reasoningDelta
                )
              : state.thinkingBubbles,
          };
        });
      };

      const unlisteners: Array<() => void> = [];
      try {
      const un1 = await agentIpc.onAgentConversationUpdate((conv) => {
        if (conv.id === get().activeConversationId) {
          flushStreamDeltas();
        }
        set((state) => {
          const isActive = state.activeConversationId === conv.id;
          let clearStream = false;
          if (isActive && state.streamingMessageId) {
            const persistedIdx = conv.messages.findIndex(
              (m) => m.id === state.streamingMessageId
            );
            if (persistedIdx !== -1) {
              const persisted = conv.messages[persistedIdx];
              const hasTools = Boolean(persisted.tool_calls?.length);
              const hasLaterStep = conv.messages
                .slice(persistedIdx + 1)
                .some((m) => m.role === 'tool' || m.role === 'assistant');
              clearStream = hasTools || hasLaterStep;
            }
          }
          return {
            conversations: upsertConversation(state.conversations, conv),
            activeConversation: isActive ? conv : state.activeConversation,
            ...(clearStream
              ? {
                  streamingContent: '',
                  streamingReasoning: '',
                  streamingMessageId: null,
                }
              : {}),
          };
        });
      });
      unlisteners.push(un1);

      const un2 = await agentIpc.onAgentStreamDelta((delta) => {
        if (delta.conversation_id !== get().activeConversationId) return;
        const messageId = delta.message_id || null;
        if (
          pendingStreamDelta &&
          (pendingStreamDelta.conversationId !== delta.conversation_id ||
            pendingStreamDelta.messageId !== messageId)
        ) {
          flushStreamDeltas();
        }

        if (!pendingStreamDelta) {
          pendingStreamDelta = {
            conversationId: delta.conversation_id,
            messageId,
            content: [],
            reasoning: [],
          };
        }
        pendingStreamDelta.content.push(delta.content_delta || '');
        pendingStreamDelta.reasoning.push(delta.reasoning_delta || '');

        if (streamFlushTimer === null) {
          streamFlushTimer = setTimeout(flushStreamDeltas, STREAM_DELTA_BATCH_MS);
        }
      });
      unlisteners.push(un2);

      const un3 = await agentIpc.onAgentTaskUpdate((task) => {
        const finished = isTerminalTaskStatus(task.status);
        const matchesActive =
          task.id === get().activeTaskId ||
          task.conversation_id === get().activeConversationId;
        if (finished && matchesActive) {
          flushStreamDeltas();
        }

        set((state) => {
          const previousTask = state.tasks.find((candidate) => candidate.id === task.id);
          const completedSpeed =
            task.status === 'completed' &&
            previousTask?.status !== 'completed' &&
            task.conversation_id === state.activeConversationId &&
            Number.isFinite(state.telemetry.tokensPerSec)
              ? state.telemetry.tokensPerSec
              : 0;
          const tokenSpeedHistoryByConversation =
            completedSpeed > 0
              ? {
                  ...state.tokenSpeedHistoryByConversation,
                  [task.conversation_id]: [
                    ...(state.tokenSpeedHistoryByConversation[task.conversation_id] || []),
                    completedSpeed,
                  ].slice(-TOKEN_SPEED_HISTORY_LIMIT),
                }
              : state.tokenSpeedHistoryByConversation;

          return {
            activeTaskId:
              finished && state.activeTaskId === task.id
                ? null
                : !finished && matchesActive
                  ? task.id
                  : state.activeTaskId,
            isStreaming: finished && matchesActive ? false : state.isStreaming,
            isStopping: finished && matchesActive ? false : state.isStopping,
            pendingApprovals: finished
              ? state.pendingApprovals.filter((a) => a.conversation_id !== task.conversation_id)
              : state.pendingApprovals,
            pendingQuestions: finished
              ? state.pendingQuestions.filter((q) => q.conversation_id !== task.conversation_id)
              : state.pendingQuestions,
            pendingPlanReviews: finished
              ? state.pendingPlanReviews.filter((r) => r.conversation_id !== task.conversation_id)
              : state.pendingPlanReviews,
            error:
              matchesActive && task.status === 'failed'
                ? task.error || 'Agent task failed'
                : state.error,
            tasks: upsertTask(state.tasks, task),
            tokenSpeedHistoryByConversation,
          };
        });

        if (finished && task.conversation_id) {
          agentIpc
            .getConversation(task.conversation_id)
            .then((conv) => {
              if (!conv) return;
              set((state) => {
                const isActive = state.activeConversationId === conv.id;
                return {
                  conversations: upsertConversation(state.conversations, conv),
                  activeConversation: isActive ? conv : state.activeConversation,
                  streamingContent: isActive ? '' : state.streamingContent,
                  streamingReasoning: isActive ? '' : state.streamingReasoning,
                  streamingMessageId: isActive ? null : state.streamingMessageId,
                };
              });
            })
            .catch(() => {});
        }
      });
      unlisteners.push(un3);

      const un4 = await agentIpc.onAgentAskQuestion((q) => {
        set((state) => {
          const exists = state.pendingQuestions.some(
            (pending) => pending.question_id === q.question_id
          );
          return {
            pendingQuestions: exists
              ? state.pendingQuestions.map((pending) =>
                  pending.question_id === q.question_id ? q : pending
                )
              : [...state.pendingQuestions, q],
          };
        });
      });
      unlisteners.push(un4);

      const un5 = await agentIpc.onAgentCommandApproval((a) => {
        set((state) => {
          const exists = state.pendingApprovals.some(
            (pending) => pending.approval_id === a.approval_id
          );
          return {
            pendingApprovals: exists
              ? state.pendingApprovals.map((pending) =>
                  pending.approval_id === a.approval_id ? a : pending
                )
              : [...state.pendingApprovals, a],
          };
        });
      });
      unlisteners.push(un5);

      const un5b = await agentIpc.onAgentCommandApprovalResolved((ev) => {
        set((state) => ({
          pendingApprovals: state.pendingApprovals.filter(
            (pending) => pending.approval_id !== ev.approval_id
          ),
        }));
      });
      unlisteners.push(un5b);

      const un6 = await agentIpc.onAgentPlanReview((pr) => {
        set((state) => {
          const exists = state.pendingPlanReviews.some(
            (pending) => pending.review_id === pr.review_id
          );
          return {
            pendingPlanReviews: exists
              ? state.pendingPlanReviews.map((pending) =>
                  pending.review_id === pr.review_id ? pr : pending
                )
              : [...state.pendingPlanReviews, pr],
          };
        });
      });
      unlisteners.push(un6);

      const un7 = await agentIpc.onAgentTelemetry((t) => {
        set((state) => {
          if (t.conversation_id && t.conversation_id !== state.activeConversationId) {
            return state;
          }
          return {
            telemetry: {
              modelState: t.model_state || 'ready',
              tokensGenerated: t.tokens_generated ?? state.telemetry.tokensGenerated,
              tokensPerSec:
                t.tokens_per_sec > 0 ? t.tokens_per_sec : state.telemetry.tokensPerSec,
              contextTokens: t.context_tokens ?? state.telemetry.contextTokens,
              contextLimit: t.context_limit || state.telemetry.contextLimit,
            },
          };
        });
      });
      unlisteners.push(un7);

      const un8 = await agentIpc.onAgentBgTask((ev) => {
        set((state) => {
          const upsertBg = (conv: Conversation): Conversation => {
            const prev = conv.background_tasks || [];
            const idx = prev.findIndex((t) => t.task_id === ev.task_id);
            const entry = {
              task_id: ev.task_id,
              command: ev.command,
              cwd: ev.cwd,
              status: ev.status,
              exit_code: ev.exit_code ?? null,
              output_preview: ev.output_preview || '',
            };
            const next =
              idx >= 0
                ? prev.map((t, i) => (i === idx ? entry : t))
                : [...prev, entry];
            return { ...conv, background_tasks: next };
          };

          return {
            conversations: state.conversations.map((c) =>
              c.id === ev.conversation_id ? upsertBg(c) : c
            ),
            activeConversation:
              state.activeConversation &&
              state.activeConversation.id === ev.conversation_id
                ? upsertBg(state.activeConversation)
                : state.activeConversation,
          };
        });
      });
      unlisteners.push(un8);

      const un9 = await agentIpc.onAgentOpenTerminal((ev) => {
        if (ev.terminal) {
          useTerminalStore
            .getState()
            .registerTerminal(ev.terminal, ev.conversation_id, true);
        }
        useTerminalStore.getState().setActiveSurface('artifact');
        const app = useAppStore.getState();
        app.setArtifactPaneTab('terminal');
        app.setArtifactPaneOpen(true);
      });
      unlisteners.push(un9);

      const un10 = await agentIpc.onAgentOpenBrowser((ev) => {
        if (ev.session) {
          useBrowserStore
            .getState()
            .registerSession(ev.session, ev.conversation_id, true);
        }
        const app = useAppStore.getState();
        app.setArtifactPaneTab('browser');
        app.setArtifactPaneOpen(true);
      });
      unlisteners.push(un10);

      activeListenerCleanup = () => {
        flushStreamDeltas();
        for (const unlisten of unlisteners) unlisten();
      };
      } catch (error) {
        for (const unlisten of unlisteners) unlisten();
        throw error;
      }
        })().catch((error) => {
          listenerInitPromise = null;
          throw error;
        });
      }

      try {
        await listenerInitPromise;
      } catch (error) {
        listenerRefCount = Math.max(0, listenerRefCount - 1);
        throw error;
      }

      let cleaned = false;
      return () => {
        if (cleaned) return;
        cleaned = true;
        listenerRefCount = Math.max(0, listenerRefCount - 1);
        if (listenerRefCount === 0) {
          const cleanup = activeListenerCleanup;
          activeListenerCleanup = null;
          listenerInitPromise = null;
          cleanup?.();
        }
      };
    },

    fetchConversations: async () => {
      if (!isTauri()) return;
      set({ loading: true, error: null });
      try {
        const conversations = await agentIpc.listConversations();
        set((state) => {
          const activeId = state.activeConversationId || conversations[0]?.id || null;
          const activeChanged = activeId !== state.activeConversationId;
          return {
            conversations,
            activeConversationId: activeId,
            activeConversation: conversations.find((c) => c.id === activeId) || null,
            ...(activeChanged
              ? {
                  telemetry: {
                    modelState: 'ready',
                    tokensGenerated: 0,
                    tokensPerSec: 0,
                    contextTokens: 0,
                    contextLimit: DEFAULT_CONTEXT_LIMIT,
                  },
                  thinkingBubbles: [],
                }
              : {}),
            loading: false,
          };
        });
      } catch (error) {
        set({ error: formatTauriError(error), loading: false });
      }
    },

    setActiveWorktreeMode: (mode) => set({ activeWorktreeMode: mode }),

    createConversation: async (title, systemPrompt, workspacePath, projectId, worktreeMode) => {
      if (creatingConversation) return null;
      creatingConversation = true;
      try {
        const effectiveMode = worktreeMode ?? get().activeWorktreeMode;
        if (!isTauri()) {
          const conv: Conversation = {
            id: `local-${Date.now()}`,
            title: title || 'New Conversation',
            messages: [],
            created_at: new Date().toISOString(),
            updated_at: new Date().toISOString(),
            workspace_path: workspacePath,
            project_id: projectId ?? null,
            worktree_mode: effectiveMode,
          };
          set((state) => ({
            conversations: upsertConversation(state.conversations, conv),
            activeConversationId: conv.id,
            activeConversation: conv,
            telemetry: {
              modelState: 'ready',
              tokensGenerated: 0,
              tokensPerSec: 0,
              contextTokens: 0,
              contextLimit: DEFAULT_CONTEXT_LIMIT,
            },
          }));
          return conv;
        }
        set({ loading: true, error: null });
        try {
          const conversation = await agentIpc.createConversation({
            title: title ?? null,
            system_prompt: systemPrompt ?? null,
            workspace_path: workspacePath ?? null,
            ...(projectId ? { project_id: projectId } : {}),
            ...(worktreeMode ? { worktree_mode: worktreeMode } : {}),
          });
          set((state) => ({
            conversations: upsertConversation(state.conversations, conversation),
            activeConversationId: conversation.id,
            activeConversation: conversation,
            telemetry: {
              modelState: 'ready',
              tokensGenerated: 0,
              tokensPerSec: 0,
              contextTokens: 0,
              contextLimit: DEFAULT_CONTEXT_LIMIT,
            },
            loading: false,
          }));
          return conversation;
        } catch (error) {
          set({ error: formatTauriError(error), loading: false });
          return null;
        }
      } finally {
        creatingConversation = false;
      }
    },

    moveConversationToProject: async (conversationId, projectId, workspacePath, worktreeMode) => {
      if (!isTauri()) {
        let updatedConv: Conversation | null = null;
        set((state) => {
          const updated = state.conversations.map((c) => {
            if (c.id !== conversationId) return c;
            updatedConv = {
              ...c,
              project_id: projectId || null,
              workspace_path: workspacePath ?? c.workspace_path,
              worktree_mode: worktreeMode ?? c.worktree_mode ?? state.activeWorktreeMode,
              updated_at: new Date().toISOString(),
            };
            return updatedConv;
          });
          return {
            conversations: updated,
            activeConversation:
              state.activeConversationId === conversationId && updatedConv
                ? updatedConv
                : state.activeConversation,
          };
        });
        return updatedConv;
      }
      try {
        const updated = await agentIpc.moveConversationToProject({
          conversation_id: conversationId,
          project_id: projectId ?? '',
          workspace_path: workspacePath ?? null,
          worktree_mode: worktreeMode ?? null,
        });
        set((state) => ({
          conversations: upsertConversation(state.conversations, updated),
          activeConversation:
            state.activeConversationId === updated.id ? updated : state.activeConversation,
        }));
        return updated;
      } catch (error) {
        set({ error: formatTauriError(error) });
        return null;
      }
    },

    addReferencedConversation: (targetConversationId, ref) => {
      if (!targetConversationId || !ref.conversation_id || targetConversationId === ref.conversation_id) {
        return;
      }
      set((state) => {
        const existing = state.pendingReferencesByConversation[targetConversationId] || [];
        if (existing.some((r) => r.conversation_id === ref.conversation_id)) {
          return state;
        }
        return {
          pendingReferencesByConversation: {
            ...state.pendingReferencesByConversation,
            [targetConversationId]: [...existing, ref],
          },
        };
      });
    },

    removeReferencedConversation: (targetConversationId, refConversationId) => {
      set((state) => {
        const existing = state.pendingReferencesByConversation[targetConversationId] || [];
        const next = existing.filter((r) => r.conversation_id !== refConversationId);
        return {
          pendingReferencesByConversation: {
            ...state.pendingReferencesByConversation,
            [targetConversationId]: next,
          },
        };
      });
    },

    clearReferencedConversations: (targetConversationId) => {
      set((state) => {
        if (!(targetConversationId in state.pendingReferencesByConversation)) {
          return state;
        }
        const next = { ...state.pendingReferencesByConversation };
        delete next[targetConversationId];
        return { pendingReferencesByConversation: next };
      });
    },

    renameConversation: async (conversationId, title) => {
      const trimmed = title.trim();
      if (!trimmed) {
        return null;
      }
      if (!isTauri()) {
        let updatedConv: Conversation | null = null;
        set((state) => {
          const updated = state.conversations.map((c) => {
            if (c.id !== conversationId) return c;
            updatedConv = {
              ...c,
              title: trimmed,
              updated_at: new Date().toISOString(),
            };
            return updatedConv;
          });
          return {
            conversations: updated,
            activeConversation:
              state.activeConversationId === conversationId && updatedConv
                ? updatedConv
                : state.activeConversation,
          };
        });
        return updatedConv;
      }
      try {
        const updated = await agentIpc.renameConversation(conversationId, trimmed);
        set((state) => ({
          conversations: upsertConversation(state.conversations, updated),
          activeConversation:
            state.activeConversationId === updated.id ? updated : state.activeConversation,
        }));
        return updated;
      } catch (error) {
        set({ error: formatTauriError(error) });
        return null;
      }
    },

    setConversationReasoningEffort: async (conversationId, reasoningEffort) => {
      if (!isTauri()) {
        set((state) => {
          const updated = state.conversations.map((c) =>
            c.id === conversationId ? { ...c, reasoning_effort: reasoningEffort } : c
          );
          return {
            conversations: updated,
            activeConversation:
              state.activeConversationId === conversationId && state.activeConversation
                ? { ...state.activeConversation, reasoning_effort: reasoningEffort }
                : state.activeConversation,
          };
        });
        return;
      }
      try {
        const updated = await agentIpc.setConversationReasoningEffort(
          conversationId,
          reasoningEffort
        );
        set((state) => ({
          conversations: upsertConversation(state.conversations, updated),
          activeConversation:
            state.activeConversationId === updated.id ? updated : state.activeConversation,
        }));
      } catch (error) {
        set({ error: formatTauriError(error) });
      }
    },

    deleteConversation: async (conversationId) => {
      try {
        if (isTauri()) {
          await agentIpc.deleteConversation(conversationId);
        }
        set((state) => {
          const remaining = state.conversations.filter((c) => c.id !== conversationId);
          const tokenSpeedHistoryByConversation = {
            ...state.tokenSpeedHistoryByConversation,
          };
          delete tokenSpeedHistoryByConversation[conversationId];
          const nextActive =
            state.activeConversationId === conversationId
              ? remaining[0] || null
              : state.activeConversation;
          const resetStream = state.activeConversationId === conversationId;
          const nextPendingReferences = { ...state.pendingReferencesByConversation };
          delete nextPendingReferences[conversationId];
          return {
            conversations: remaining,
            tokenSpeedHistoryByConversation,
            pendingQuestions: state.pendingQuestions.filter(
              (q) => q.conversation_id !== conversationId
            ),
            pendingApprovals: state.pendingApprovals.filter(
              (a) => a.conversation_id !== conversationId
            ),
            pendingPlanReviews: state.pendingPlanReviews.filter(
              (r) => r.conversation_id !== conversationId
            ),
            pendingReferencesByConversation: nextPendingReferences,
            activeConversationId: nextActive?.id || null,
            activeConversation: nextActive,
            ...(resetStream
              ? {
                  activeTaskId: null,
                  isStopping: false,
                  isStreaming: false,
                  streamingContent: '',
                  streamingReasoning: '',
                  streamingMessageId: null,
                  telemetry: {
                    modelState: 'ready',
                    tokensGenerated: 0,
                    tokensPerSec: 0,
                    contextTokens: 0,
                    contextLimit: DEFAULT_CONTEXT_LIMIT,
                  },
                  thinkingBubbles: [],
                }
              : {}),
          };
        });
        useAppStore.getState().clearConversationContext(conversationId);
      } catch (error) {
        set({ error: formatTauriError(error) });
      }
    },

    setActiveConversation: (conversationId) => {
      set((state) => ({
        activeConversationId: conversationId,
        activeConversation: state.conversations.find((c) => c.id === conversationId) || null,
        telemetry: {
          modelState: 'ready',
          tokensGenerated: 0,
          tokensPerSec: 0,
          contextTokens: 0,
          contextLimit: DEFAULT_CONTEXT_LIMIT,
        },
        activeTaskId: conversationId === state.activeConversationId ? state.activeTaskId : null,
        isStopping: conversationId === state.activeConversationId ? state.isStopping : false,
        streamingContent: '',
        streamingReasoning: '',
        streamingMessageId: null,
        isStreaming: false,
        thinkingBubbles:
          conversationId === state.activeConversationId ? state.thinkingBubbles : [],
      }));
    },

    sendMessage: async (
      conversationId,
      content,
      providerId,
      model,
      workspacePath,
      projectId,
      worktreeMode,
      images: string[] = [],
      referencedConversations: Array<{ conversation_id: string; excerpt?: string | null }> = [],
      retry = false
    ) => {
      const stateSnapshot = get();
      if (
        stateSnapshot.isStreaming &&
        stateSnapshot.activeTaskId &&
        stateSnapshot.activeConversationId === conversationId
      ) {
        if (!isTauri()) {
          return;
        }
        try {
          const steered = await agentIpc.steerAgentTask(conversationId, content, images);
          if (steered) {
            set({ error: null });
            return;
          }
          // Task finished right before steering landed — fall through and start a new turn.
        } catch (error) {
          set({ error: formatTauriError(error) });
          return;
        }
      }
      const effectiveMode = worktreeMode ?? get().activeWorktreeMode;
      const optimisticUserMsg: ConversationMessage = {
        id: `u-${Date.now()}`,
        role: 'user',
        content,
        images,
        created_at: new Date().toISOString(),
      };
      set((state) => {
        const updated = state.conversations.map((c) =>
          c.id === conversationId
            ? {
                ...c,
                project_id: projectId !== undefined ? projectId : c.project_id,
                worktree_mode: effectiveMode || c.worktree_mode,
                messages: [...c.messages, optimisticUserMsg],
              }
            : c
        );
        return {
          error: null,
          isStreaming: true,
          telemetry: {
            ...state.telemetry,
            modelState: 'thinking',
            tokensGenerated: 0,
            tokensPerSec: 0,
          },
          streamingContent: '',
          streamingReasoning: '',
          streamingMessageId: null,
          conversations: updated,
          activeConversation:
            state.activeConversationId === conversationId
              ? updated.find((c) => c.id === conversationId) || state.activeConversation
              : state.activeConversation,
        };
      });

      if (!isTauri()) {
        const assistantMsg: ConversationMessage = {
          id: `a-${Date.now()}`,
          role: 'assistant',
          content:
            'Browser preview mode: start the Tauri desktop app and connect an OpenAI-compatible server to run the full Rust agent loop.',
          created_at: new Date().toISOString(),
        };
        set((state) => {
          const updated = state.conversations.map((c) =>
            c.id === conversationId ? { ...c, messages: [...c.messages, assistantMsg] } : c
          );
          return {
            conversations: updated,
            activeConversation: updated.find((c) => c.id === conversationId) || null,
            isStreaming: false,
          };
        });
        return;
      }

      try {
        const task = await agentIpc.startAgentTask({
          conversation_id: conversationId,
          prompt: content,
          images,
          system_prompt: null,
          provider_id: providerId ?? null,
          model: model ?? null,
          workspace_path: workspacePath ?? null,
          project_id: projectId ?? null,
          worktree_mode: effectiveMode ?? null,
          referenced_conversations: referencedConversations,
          retry,
        });
        set((state) => ({
          tasks: upsertTask(state.tasks, task),
          activeTaskId: task.id,
        }));
      } catch (error) {
        set({ error: formatTauriError(error), isStreaming: false });
      }
    },

    regenerateLastResponse: (conversationId, providerId, model, workspacePath) =>
      get().retryLastPrompt(conversationId, providerId, model, workspacePath),

    retryLastPrompt: async (conversationId, providerId, model, workspacePath) => {
      const targetId = conversationId || get().activeConversationId;
      if (!targetId) {
        set({ error: 'No active conversation to retry' });
        return;
      }
      const conv = get().conversations.find((c) => c.id === targetId);
      const messages = conv?.messages || [];
      const idx = messages.map((m) => m.role).lastIndexOf('user');
      if (!conv || idx < 0) {
        set({ error: 'No user message found to retry' });
        return;
      }
      const last = messages[idx];
      set((state) => {
        const updated = state.conversations.map((c) =>
          c.id === targetId ? { ...c, messages: c.messages.slice(0, idx) } : c
        );
        return {
          conversations: updated,
          activeConversation:
            state.activeConversationId === targetId
              ? updated.find((c) => c.id === targetId) || state.activeConversation
              : state.activeConversation,
        };
      });
      await get().sendMessage(
        targetId,
        last.content,
        providerId,
        model,
        workspacePath,
        conv.project_id ?? null,
        conv.worktree_mode ?? get().activeWorktreeMode,
        last.images ?? [],
        [],
        true
      );
    },

    startAgentTask: async (
      prompt,
      conversationId,
      systemPrompt,
      providerId,
      model,
      workspacePath,
      projectId,
      worktreeMode
    ) => {
      if (!isTauri()) return null;
      const effectiveMode = worktreeMode ?? get().activeWorktreeMode;
      set((state) => ({
        error: null,
        isStreaming: true,
        telemetry: {
          ...state.telemetry,
          modelState: 'thinking',
          tokensGenerated: 0,
          tokensPerSec: 0,
        },
        streamingContent: '',
        streamingReasoning: '',
        streamingMessageId: null,
      }));
      try {
        const task = await agentIpc.startAgentTask({
          conversation_id: conversationId ?? null,
          prompt,
          system_prompt: systemPrompt ?? null,
          provider_id: providerId ?? null,
          model: model ?? null,
          workspace_path: workspacePath ?? null,
          project_id: projectId ?? null,
          worktree_mode: effectiveMode ?? null,
        });
        set((state) => ({
          tasks: upsertTask(state.tasks, task),
          activeTaskId: task.id,
        }));
        if (!get().activeConversationId && task.conversation_id) {
          agentIpc
            .getConversation(task.conversation_id)
            .then((conv) => {
              if (!conv) return;
              set((state) => ({
                conversations: upsertConversation(state.conversations, conv),
                activeConversationId: state.activeConversationId ?? conv.id,
                activeConversation: state.activeConversation ?? conv,
                ...(!state.activeConversationId
                  ? {
                      telemetry: {
                        modelState: 'ready',
                        tokensGenerated: 0,
                        tokensPerSec: 0,
                        contextTokens: 0,
                        contextLimit: DEFAULT_CONTEXT_LIMIT,
                      },
                    }
                  : {}),
              }));
            })
            .catch(() => {});
        }
        return task;
      } catch (error) {
        set({ error: formatTauriError(error), isStreaming: false });
        return null;
      }
    },

    cancelAgentTask: async (taskId) => {
      const targetConvId =
        get().tasks.find((t) => t.id === taskId)?.conversation_id ??
        get().activeConversationId;
      set((state) => ({
        isStopping: true,
        isStreaming: false,
        activeTaskId: null,
        streamingContent: '',
        streamingReasoning: '',
        streamingMessageId: null,
        pendingApprovals: targetConvId
          ? state.pendingApprovals.filter((a) => a.conversation_id !== targetConvId)
          : state.pendingApprovals,
        pendingQuestions: targetConvId
          ? state.pendingQuestions.filter((q) => q.conversation_id !== targetConvId)
          : state.pendingQuestions,
        pendingPlanReviews: targetConvId
          ? state.pendingPlanReviews.filter((pr) => pr.conversation_id !== targetConvId)
          : state.pendingPlanReviews,
      }));
      if (!isTauri()) {
        set({ isStopping: false });
        return;
      }
      try {
        await agentIpc.cancelAgentTask(taskId);
      } catch (error) {
        set({ error: formatTauriError(error) });
      } finally {
        set({ isStopping: false });
      }
    },

    stopActiveConversation: async (conversationId) => {
      const state = get();
      const targetConvId = conversationId ?? state.activeConversationId;
      if (state.activeTaskId) {
        await get().cancelAgentTask(state.activeTaskId);
        return;
      }
      set((s) => ({
        isStopping: true,
        isStreaming: false,
        activeTaskId: null,
        streamingContent: '',
        streamingReasoning: '',
        streamingMessageId: null,
        pendingApprovals: targetConvId
          ? s.pendingApprovals.filter((a) => a.conversation_id !== targetConvId)
          : s.pendingApprovals,
        pendingQuestions: targetConvId
          ? s.pendingQuestions.filter((q) => q.conversation_id !== targetConvId)
          : s.pendingQuestions,
        pendingPlanReviews: targetConvId
          ? s.pendingPlanReviews.filter((pr) => pr.conversation_id !== targetConvId)
          : s.pendingPlanReviews,
      }));
      if (!isTauri() || !targetConvId) {
        set({ isStopping: false });
        return;
      }
      try {
        await agentIpc.cancelConversationTasks(targetConvId);
      } catch (error) {
        set({ error: formatTauriError(error) });
      } finally {
        set({ isStopping: false });
      }
    },

    answerQuestion: async (questionId, answers) => {
      const question = get().pendingQuestions.find((q) => q.question_id === questionId);
      if (!question) return;
      set((state) => ({
        pendingQuestions: state.pendingQuestions.filter((q) => q.question_id !== questionId),
      }));
      if (isTauri()) {
        try {
          await agentIpc.answerQuestion(questionId, answers);
        } catch (error) {
          set((state) => ({
            pendingQuestions: state.pendingQuestions.some((q) => q.question_id === questionId)
              ? state.pendingQuestions
              : [...state.pendingQuestions, question],
            error: formatTauriError(error),
          }));
        }
      }
    },

    approveCommand: async (approvalId, approved, alwaysAllowPattern) => {
      const idx = get().pendingApprovals.findIndex((a) => a.approval_id === approvalId);
      if (idx === -1) return;
      const approval = get().pendingApprovals[idx];
      set((state) => ({
        pendingApprovals: state.pendingApprovals.filter((a) => a.approval_id !== approvalId),
      }));
      if (isTauri()) {
        try {
          await agentIpc.approveCommand(approvalId, approved, alwaysAllowPattern);
        } catch (error) {
          set((state) => {
            if (state.pendingApprovals.some((a) => a.approval_id === approvalId)) {
              return { error: formatTauriError(error) };
            }
            // Restore at original index instead of re-appending to the end so
            // keyboard shortcut ordering never rotates stale cards through the queue.
            const next = [...state.pendingApprovals];
            next.splice(Math.min(idx, next.length), 0, approval);
            return {
              pendingApprovals: next,
              error: formatTauriError(error),
            };
          });
        }
      }
    },

    submitPlanReview: async (reviewId, approved, feedback) => {
      const review = get().pendingPlanReviews.find((r) => r.review_id === reviewId);
      if (!review) return;
      set((state) => ({
        pendingPlanReviews: state.pendingPlanReviews.filter((r) => r.review_id !== reviewId),
      }));
      if (isTauri()) {
        try {
          await agentIpc.answerQuestion(reviewId, {
            approved,
            feedback: feedback || '',
          });
        } catch (error) {
          set((state) => ({
            pendingPlanReviews: state.pendingPlanReviews.some((r) => r.review_id === reviewId)
              ? state.pendingPlanReviews
              : [...state.pendingPlanReviews, review],
            error: formatTauriError(error),
          }));
        }
      }
    },

    clearError: () => set({ error: null }),
    dismissThinkingBubble: (id) =>
      set((state) => ({
        thinkingBubbles: removeThinkingBubble(state.thinkingBubbles, id),
      })),
    clearThinkingBubbles: () => set({ thinkingBubbles: [] }),
  };
});

useAppStore.getState().syncConversationContext(useConversationStore.getState().activeConversationId);
useConversationStore.subscribe((state, prev) => {
  if (state.activeConversationId !== prev.activeConversationId) {
    useAppStore.getState().syncConversationContext(state.activeConversationId);
  }
});
