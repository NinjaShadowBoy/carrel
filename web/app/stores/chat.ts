// Ephemeral proactive assistant chat store.
// Strictly persisted in browser sessionStorage (`carrel.assistant.chat`, capped at 50 KB).
// Never writes to the learner's library folder.
import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { deleteChatThread, streamChatTurn } from '~/api/client'
import type { ChatToolCall, ChatUsage, ChatWireMessage, ProviderId } from '~/api/types'
import {
  describeToolCall,
  executeToolCall,
  getActionTier,
  getEffectiveScope,
  getToolDefinitions,
  isToolAllowed,
  type ActionContext,
  type ActionTier,
  type ToolProposalMeta,
} from '~/lib/actions'
import { buildContextSnapshot } from '~/lib/proactiveContext'
import { useAppStore } from './app'
import { useJobsStore } from './jobs'
import { useLibraryStore } from './library'
import { useUiStore } from './ui'

export const CHAT_STORAGE_KEY = 'carrel.assistant.chat'
export const CHAT_THREADS_KEY = 'carrel.assistant.threads'
export const CHAT_PREFS_KEY = 'carrel.assistant.prefs'
export const CHAT_MAX_MESSAGES = 24
export const CHAT_MAX_THREADS = 8
export const CHAT_MAX_BYTES = 50 * 1024
export const CHAT_MAX_AUTO_HOPS = 5

export interface ChatToolLog {
  id: string
  name: string
  tier: ActionTier
  ok: boolean
  summary?: string
  error?: string
  argsPreview?: string
  outputPreview?: string
  canUndo?: boolean
  undone?: boolean
}

export interface ChatActivityItem {
  id: string
  kind: string
  text: string
  phase: string
}

export interface ChatProposalStep {
  id: string
  name: string
  arguments: Record<string, unknown>
  selected: boolean
  meta: ToolProposalMeta
}

export interface ChatProposal {
  id: string
  status: 'pending' | 'approved' | 'cancelled'
  steps: ChatProposalStep[]
}

export interface ChatAttachmentMeta {
  id: string
  name: string
  size: number
  type: string
  savedCourse?: string
  savedPaths?: string[]
}

export type ChatInlineSegment =
  | { kind: 'text'; text: string }
  | { kind: 'course'; id: string; label: string }
  | { kind: 'file'; id: string; label: string }

export interface ChatMessage {
  id: string
  role: 'user' | 'assistant' | 'tool'
  content: string
  at: string
  provider?: string
  model?: string
  thinking?: string
  thinkingMs?: number
  activities?: ChatActivityItem[]
  elapsedMs?: number
  attachments?: ChatAttachmentMeta[]
  inlineSegments?: ChatInlineSegment[]
  toolCalls?: ChatToolCall[]
  toolCallId?: string
  toolName?: string
  toolLogs?: ChatToolLog[]
  proposal?: ChatProposal
  usage?: ChatUsage
}

export interface ChatCliSession {
  sessionId: string
  lastSyncedMessageId: string | null
}

export interface ChatThread {
  id: string
  title: string
  updatedAt: string
  messages: ChatMessage[]
  cliSessions?: Record<string, ChatCliSession>
}

interface ChatPrefs {
  provider: ProviderId | ''
  model: string
  expanded: boolean
}

let msgSeq = 0
const uid = (prefix: string) => `${prefix}_${Date.now()}_${++msgSeq}`
// Runtime-only undo handlers (functions cannot be serialized to sessionStorage).
const undoHandlers = new Map<string, () => Promise<void>>()

function byteLength(s: string): number {
  if (typeof TextEncoder !== 'undefined') return new TextEncoder().encode(s).length
  return s.length * 2
}

function previewText(raw: unknown, max = 1200): string {
  try {
    const s = typeof raw === 'string' ? raw : JSON.stringify(raw, null, 2)
    return s.length > max ? `${s.slice(0, max)}…` : s
  } catch {
    return ''
  }
}

/** Enforce both 24-message cap and 50 KB serialized byte cap, keeping newest messages. */
export function trimChatHistory(list: ChatMessage[]): ChatMessage[] {
  let out = list.length > CHAT_MAX_MESSAGES ? list.slice(-CHAT_MAX_MESSAGES) : [...list]
  while (out.length > 0 && byteLength(JSON.stringify(out)) > CHAT_MAX_BYTES) {
    out = out.slice(1)
  }
  return out
}

function trimThreads(list: ChatThread[]): ChatThread[] {
  let out = list.slice(0, CHAT_MAX_THREADS).map((t) => ({
    ...t,
    messages: trimChatHistory(t.messages),
  }))
  while (out.length > 1 && byteLength(JSON.stringify(out)) > CHAT_MAX_BYTES) {
    out = out.slice(0, -1)
  }
  return out
}

function makeThread(messages: ChatMessage[] = []): ChatThread {
  const firstUser = messages.find((m) => m.role === 'user')?.content.trim()
  return {
    id: uid('thr'),
    title: firstUser ? firstUser.slice(0, 48) : '',
    updatedAt: new Date().toISOString(),
    messages,
  }
}

function readThreads(): ChatThread[] {
  if (typeof window === 'undefined' || !window.sessionStorage) return [makeThread()]
  try {
    const rawThreads = window.sessionStorage.getItem(CHAT_THREADS_KEY)
    if (rawThreads) {
      const parsed: unknown = JSON.parse(rawThreads)
      if (Array.isArray(parsed) && parsed.length > 0) {
        return trimThreads(parsed as ChatThread[])
      }
    }
    // Migrate single legacy thread if present.
    const rawLegacy = window.sessionStorage.getItem(CHAT_STORAGE_KEY)
    if (rawLegacy) {
      const parsed: unknown = JSON.parse(rawLegacy)
      if (Array.isArray(parsed) && parsed.length > 0) {
        return [makeThread(trimChatHistory(parsed as ChatMessage[]))]
      }
    }
  } catch {
    /* ignore corrupt sessionStorage */
  }
  return [makeThread()]
}

function writeThreads(list: ChatThread[], activeId: string) {
  if (typeof window === 'undefined' || !window.sessionStorage) return
  try {
    const trimmed = trimThreads(list)
    window.sessionStorage.setItem(CHAT_THREADS_KEY, JSON.stringify(trimmed))
    const active = trimmed.find((t) => t.id === activeId) ?? trimmed[0]
    if (active) {
      window.sessionStorage.setItem(CHAT_STORAGE_KEY, JSON.stringify(active.messages))
    }
  } catch {
    /* sessionStorage quota exceeded or disabled */
  }
}

function readPrefs(): ChatPrefs {
  const fallback: ChatPrefs = { provider: '', model: '', expanded: false }
  if (typeof window === 'undefined' || !window.sessionStorage) return fallback
  try {
    const raw = window.sessionStorage.getItem(CHAT_PREFS_KEY)
    if (!raw) return fallback
    const p = JSON.parse(raw) as Partial<ChatPrefs>
    const provider =
      p.provider === 'claude' ||
      p.provider === 'codex' ||
      p.provider === 'antigravity' ||
      p.provider === 'copilot' ||
      p.provider === 'cursor' ||
      p.provider === 'kiro' ||
      p.provider === 'cline' ||
      p.provider === 'opencode' ||
      p.provider === 'kilo' ||
      p.provider === 'http'
        ? p.provider
        : ''
    return {
      provider,
      model: typeof p.model === 'string' ? p.model : '',
      expanded: Boolean(p.expanded),
    }
  } catch {
    return fallback
  }
}

function writePrefs(prefs: ChatPrefs) {
  if (typeof window === 'undefined' || !window.sessionStorage) return
  try {
    window.sessionStorage.setItem(CHAT_PREFS_KEY, JSON.stringify(prefs))
  } catch {
    /* ignore */
  }
}

function toWireMessages(list: ChatMessage[], targetProvider?: string): ChatWireMessage[] {
  return list.map((m) => {
    let content = m.content
    if (targetProvider && m.role === 'assistant' && m.provider && m.provider !== targetProvider) {
      content = `[from ${m.provider}]: ${content}`
    }
    const base: ChatWireMessage = { role: m.role, content }
    if (m.role === 'tool') {
      if (m.toolCallId) base.tool_call_id = m.toolCallId
      if (m.toolName) base.name = m.toolName
    }
    if (m.role === 'assistant' && m.toolCalls?.length) {
      base.tool_calls = m.toolCalls
    }
    return base
  })
}

// Mirrors carrel_rs::api::chat::supports_cli_resume: only providers whose
// adapter accepts a resume flag and round-trips a session id.
const RESUMABLE_CLI_PROVIDERS = new Set([
  'claude',
  'codex',
  'antigravity',
  'copilot',
  'cursor',
  'cline',
  'opencode',
  'kilo',
  'qwen',
  'grok',
])

function supportsCliResume(provider: string): boolean {
  return RESUMABLE_CLI_PROVIDERS.has(provider)
}

function clearThreadCliSession(thread: ChatThread, provider: string) {
  if (!thread.cliSessions?.[provider]) return
  const next = { ...thread.cliSessions }
  delete next[provider]
  thread.cliSessions = Object.keys(next).length ? next : undefined
}

function cleanupThreadServerDir(thread: ChatThread) {
  if (thread.cliSessions && Object.keys(thread.cliSessions).length > 0) {
    void deleteChatThread(thread.id)
  }
}

export const useChatStore = defineStore('chat', () => {
  const initialThreads = readThreads()
  const threads = ref<ChatThread[]>(initialThreads)
  const activeThreadId = ref<string>(initialThreads[0]!.id)
  const prefs = readPrefs()

  const selectedProvider = ref<ProviderId | ''>(prefs.provider)
  const selectedModel = ref<string>(prefs.model)
  const expanded = ref<boolean>(prefs.expanded)

  const streaming = ref(false)
  const streamStartedAt = ref<number | null>(null)
  const error = ref<string | null>(null)
  const lastUsage = ref<ChatUsage | null>(null)
  let abortCtrl: AbortController | null = null

  const activeThread = computed<ChatThread>(() => {
    const found = threads.value.find((t) => t.id === activeThreadId.value)
    if (found) return found
    return threads.value[0]!
  })

  const messages = computed<ChatMessage[]>({
    get: () => activeThread.value.messages,
    set: (next) => {
      activeThread.value.messages = next
    },
  })

  const hasPendingProposal = computed(() =>
    messages.value.some((m) => m.proposal?.status === 'pending'),
  )
  const visibleMessages = computed(() =>
    messages.value.filter((m) => m.role !== 'tool'),
  )

  const effectiveTarget = computed<{ provider: ProviderId; model: string }>(() => {
    const appStore = useAppStore()
    const providers = appStore.info?.providers ?? []
    const settings = appStore.info?.settings
    if (selectedProvider.value) {
      const pInfo = providers.find((p) => p.id === selectedProvider.value)
      if (!pInfo || pInfo.available) {
        return {
          provider: selectedProvider.value,
          model: selectedModel.value,
        }
      }
    }
    const defaultProv = (settings?.provider || providers.find((p) => p.available)?.id || 'opencode') as ProviderId
    return {
      provider: defaultProv,
      model: selectedProvider.value === defaultProv && selectedModel.value ? selectedModel.value : (settings?.model || ''),
    }
  })

  function persist() {
    activeThread.value.messages = trimChatHistory(activeThread.value.messages)
    activeThread.value.updatedAt = new Date().toISOString()
    threads.value = trimThreads(threads.value)
    if (!threads.value.some((t) => t.id === activeThreadId.value)) {
      activeThreadId.value = threads.value[0]!.id
    }
    writeThreads(threads.value, activeThreadId.value)
  }

  function persistPrefs() {
    writePrefs({
      provider: selectedProvider.value,
      model: selectedModel.value,
      expanded: expanded.value,
    })
  }

  function setTarget(provider: ProviderId | '', model: string) {
    selectedProvider.value = provider
    selectedModel.value = model
    persistPrefs()
  }

  function toggleExpanded() {
    expanded.value = !expanded.value
    persistPrefs()
  }

  function pushMessage(msg: ChatMessage): ChatMessage {
    activeThread.value.messages.push(msg)
    if (!activeThread.value.title && msg.role === 'user' && msg.content.trim()) {
      activeThread.value.title = msg.content.trim().slice(0, 48)
    }
    persist()
    return activeThread.value.messages[activeThread.value.messages.length - 1]!
  }

  function newThread() {
    stop()
    error.value = null
    // Reuse an empty active thread instead of piling up blanks.
    if (activeThread.value.messages.length === 0) return
    const existingBlank = threads.value.find((t) => t.messages.length === 0)
    if (existingBlank) {
      activeThreadId.value = existingBlank.id
      persist()
      return
    }
    const thr = makeThread()
    threads.value.unshift(thr)
    activeThreadId.value = thr.id
    persist()
  }

  function switchThread(id: string) {
    if (id === activeThreadId.value) return
    if (!threads.value.some((t) => t.id === id)) return
    stop()
    error.value = null
    activeThreadId.value = id
    writeThreads(threads.value, activeThreadId.value)
  }

  function deleteThread(id: string) {
    const idx = threads.value.findIndex((t) => t.id === id)
    if (idx === -1) return
    const removed = threads.value[idx]!
    if (id === activeThreadId.value) stop()
    threads.value.splice(idx, 1)
    if (threads.value.length === 0) {
      const fresh = makeThread()
      threads.value.push(fresh)
      activeThreadId.value = fresh.id
    } else if (id === activeThreadId.value) {
      activeThreadId.value = threads.value[0]!.id
    }
    cleanupThreadServerDir(removed)
    persist()
  }

  function clearChat() {
    stop()
    cleanupThreadServerDir(activeThread.value)
    activeThread.value.messages = []
    activeThread.value.title = ''
    activeThread.value.cliSessions = undefined
    error.value = null
    lastUsage.value = null
    undoHandlers.clear()
    persist()
    if (typeof window !== 'undefined' && window.sessionStorage) {
      try {
        window.sessionStorage.removeItem(CHAT_STORAGE_KEY)
      } catch {
        /* ignore */
      }
    }
  }

  function stop() {
    if (abortCtrl) {
      abortCtrl.abort()
      abortCtrl = null
    }
    streaming.value = false
    streamStartedAt.value = null
  }

  function canUndo(logId: string): boolean {
    return undoHandlers.has(logId)
  }

  async function runUndo(logId: string) {
    const fn = undoHandlers.get(logId)
    if (!fn) return
    await fn()
    undoHandlers.delete(logId)
    for (const m of activeThread.value.messages) {
      const log = m.toolLogs?.find((l) => l.id === logId)
      if (log) {
        log.undone = true
        log.canUndo = false
      }
    }
    persist()
  }

  async function runAssistantLoop(ctx: ActionContext, extraCourseIds: string[] = []) {
    const appStore = useAppStore()
    const lib = useLibraryStore()
    const jobs = useJobsStore()
    const ui = useUiStore()

    streaming.value = true
    error.value = null
    abortCtrl = new AbortController()
    const target = effectiveTarget.value
    const threadId = activeThread.value.id
    const getThread = (): ChatThread | undefined => threads.value.find((t) => t.id === threadId)

    try {
      for (let hop = 0; hop < CHAT_MAX_AUTO_HOPS; hop++) {
        const currentThread = getThread()
        if (!currentThread) return

        const snapshot = buildContextSnapshot({
          routeName: String(ctx.routeName ?? ''),
          activeCourseId: ctx.activeCourseId ?? null,
          deviceScope: getEffectiveScope(ctx),
          info: appStore.info,
          courses: lib.cards,
          jobs: jobs.jobList,
        })
        if (extraCourseIds.length) {
          snapshot.pinned_courses = extraCourseIds.filter((cid) => !lib.cards.find((c) => c.id === cid)?.restricted)
        }
        const tools = getToolDefinitions({
          ...ctx,
          activeExamInProgress: ctx.activeExamInProgress ?? ui.activeExamInProgress,
        })

        const hopStart = Date.now()
        streamStartedAt.value = hopStart
        let thinkingStart: number | null = null

        currentThread.messages.push({
          id: uid('a'),
          role: 'assistant',
          content: '',
          at: new Date().toISOString(),
          provider: target.provider,
          model: target.model || undefined,
          thinking: '',
          activities: [],
          toolCalls: [],
          toolLogs: [],
        })
        persist()
        const liveAfterPush = getThread()
        if (!liveAfterPush) return
        const assistantMsg = liveAfterPush.messages[liveAfterPush.messages.length - 1]!

        const receivedCalls: ChatToolCall[] = []
        let streamErr: string | null = null
        let streamErrCode: string | undefined
        let sawDone = false
        let pendingSessionId: string | null = null
        let sessionReset = false
        let retriedStale = false

        const priorHistory = liveAfterPush.messages.slice(0, -1)
        const executeHop = async (forceFresh: boolean) => {
          streamErr = null
          streamErrCode = undefined
          sawDone = false
          pendingSessionId = null
          sessionReset = false
          receivedCalls.length = 0

          const thr = getThread()
          const canResume = supportsCliResume(target.provider)
          const saved = canResume && !forceFresh ? thr?.cliSessions?.[target.provider] : undefined
          let syncIdx = -1
          if (saved?.sessionId && saved.lastSyncedMessageId) {
            syncIdx = priorHistory.findIndex((m) => m.id === saved.lastSyncedMessageId)
          }
          const resuming = Boolean(saved?.sessionId && syncIdx !== -1 && syncIdx + 1 < priorHistory.length)
          if (saved && !resuming && !forceFresh && thr) {
            clearThreadCliSession(thr, target.provider)
          }
          const wireSlice = resuming ? priorHistory.slice(syncIdx + 1) : priorHistory

          await streamChatTurn(
            {
              messages: toWireMessages(wireSlice, resuming ? target.provider : undefined),
              context: snapshot,
              tools,
              provider: target.provider,
              model: target.model || undefined,
              ...(canResume ? { thread_id: threadId } : {}),
              ...(resuming && saved?.sessionId ? { session_id: saved.sessionId, resume: true } : {}),
            },
            (ev) => {
              if (ev.type === 'thinking') {
                if (thinkingStart === null) thinkingStart = Date.now()
                if (ev.text) {
                  assistantMsg.thinking = ev.delta
                    ? `${assistantMsg.thinking ?? ''}${ev.text}`
                    : [assistantMsg.thinking, ev.text].filter(Boolean).join('\n')
                }
                if (ev.duration_ms && ev.duration_ms > 0) {
                  assistantMsg.thinkingMs = ev.duration_ms
                } else if (thinkingStart !== null) {
                  assistantMsg.thinkingMs = Date.now() - thinkingStart
                }
              } else if (ev.type === 'activity') {
                if (!ev.text) return
                assistantMsg.activities = [
                  ...(assistantMsg.activities ?? []),
                  { id: uid('act'), kind: ev.kind, text: ev.text, phase: ev.phase },
                ].slice(-20)
              } else if (ev.type === 'delta') {
                if (thinkingStart !== null && !assistantMsg.thinkingMs) {
                  assistantMsg.thinkingMs = Date.now() - thinkingStart
                }
                assistantMsg.content += ev.text
              } else if (ev.type === 'tool_call') {
                receivedCalls.push({ id: ev.id || uid('tc'), name: ev.name, arguments: ev.arguments })
              } else if (ev.type === 'usage') {
                const u: ChatUsage = {
                  input_tokens: ev.input_tokens,
                  output_tokens: ev.output_tokens,
                  cache_read_tokens: ev.cache_read_tokens,
                }
                assistantMsg.usage = u
                lastUsage.value = u
              } else if (ev.type === 'session') {
                if (ev.reset || !ev.session_id) {
                  sessionReset = true
                  pendingSessionId = null
                } else {
                  pendingSessionId = ev.session_id
                }
              } else if (ev.type === 'done') {
                sawDone = true
              } else if (ev.type === 'error') {
                streamErr = ev.message
                streamErrCode = ev.code
              }
            },
            abortCtrl?.signal,
          )
          return resuming
        }

        const wasResuming = await executeHop(false)
        if (wasResuming && streamErrCode === 'session_stale' && !retriedStale) {
          retriedStale = true
          const thr = getThread()
          if (thr) clearThreadCliSession(thr, target.provider)
          assistantMsg.content = ''
          assistantMsg.thinking = ''
          assistantMsg.activities = []
          await executeHop(true)
        }

        assistantMsg.elapsedMs = Date.now() - hopStart
        if (thinkingStart !== null && !assistantMsg.thinkingMs) {
          assistantMsg.thinkingMs = Date.now() - thinkingStart
        }

        const thrAfter = getThread()
        if (streamErr) {
          if (thrAfter) clearThreadCliSession(thrAfter, target.provider)
          error.value = streamErr
          if (thrAfter && !assistantMsg.content && !assistantMsg.thinking && !receivedCalls.length) {
            thrAfter.messages = thrAfter.messages.filter((m) => m.id !== assistantMsg.id)
          }
          persist()
          return
        }

        if (thrAfter) {
          if (!sawDone || sessionReset) {
            // Stream ended prematurely (abort/disconnect/reset); drop session so next turn stays clean.
            clearThreadCliSession(thrAfter, target.provider)
          } else if (pendingSessionId && supportsCliResume(target.provider)) {
            thrAfter.cliSessions = {
              ...(thrAfter.cliSessions ?? {}),
              [target.provider]: {
                sessionId: pendingSessionId,
                lastSyncedMessageId: assistantMsg.id,
              },
            }
          }
        }

        if (!receivedCalls.length) {
          persist()
          return
        }

        assistantMsg.toolCalls = receivedCalls
        const autoCalls: ChatToolCall[] = []
        const approvalCalls: ChatToolCall[] = []

        for (const tc of receivedCalls) {
          const check = isToolAllowed(tc.name, tc.arguments, ctx)
          const tier = getActionTier(tc.name)
          if (!check.allowed || tier === null) {
            autoCalls.push(tc)
          } else if (tier === 2) {
            // Tier 2 ALWAYS pauses for mandatory human click — NEVER auto-run.
            approvalCalls.push(tc)
          } else {
            autoCalls.push(tc)
          }
        }

        for (const tc of autoCalls) {
          const tier = getActionTier(tc.name) ?? 0
          const res = await executeToolCall(tc.name, tc.arguments, ctx)
          const logId = uid('tl')
          if (res.undo && tier === 1 && res.ok) {
            undoHandlers.set(logId, res.undo)
          }
          assistantMsg.toolLogs = [
            ...(assistantMsg.toolLogs ?? []),
            {
              id: logId,
              name: tc.name,
              tier,
              ok: res.ok,
              summary: res.summary,
              error: res.error,
              argsPreview: previewText(tc.arguments, 800),
              outputPreview: previewText(res.output, 1000),
              canUndo: Boolean(res.undo && tier === 1 && res.ok),
              undone: false,
            },
          ]
          const thrLoop = getThread()
          if (thrLoop) {
            thrLoop.messages.push({
              id: uid('t'),
              role: 'tool',
              content: res.output,
              toolCallId: tc.id,
              toolName: tc.name,
              at: new Date().toISOString(),
            })
            persist()
          }
        }

        if (approvalCalls.length) {
          assistantMsg.proposal = {
            id: uid('prop'),
            status: 'pending',
            steps: approvalCalls.map((tc) => ({
              id: tc.id,
              name: tc.name,
              arguments: tc.arguments,
              selected: true,
              meta: describeToolCall(tc.name, tc.arguments),
            })),
          }
          persist()
          return
        }

        persist()
      }
    } catch (e) {
      const thrErr = getThread()
      if (thrErr) clearThreadCliSession(thrErr, target.provider)
      if (e instanceof Error && e.name === 'AbortError') return
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      streaming.value = false
      streamStartedAt.value = null
      abortCtrl = null
      persist()
    }
  }

  async function sendMessage(
    text: string,
    ctx: ActionContext,
    extraCourseIds: string[] = [],
    attachments: ChatAttachmentMeta[] = [],
    wireAppend = '',
    inlineSegments?: ChatInlineSegment[],
  ) {
    const clean = text.trim()
    if ((!clean && !attachments.length) || streaming.value) return
    const displayText = clean
    const wireText = wireAppend ? `${clean}${clean ? '\n\n' : ''}${wireAppend}` : clean
    const hasInlineChips = inlineSegments?.some((s) => s.kind !== 'text')
    const pushed = pushMessage({
      id: uid('u'),
      role: 'user',
      content: displayText,
      at: new Date().toISOString(),
      attachments: attachments.length ? attachments : undefined,
      inlineSegments: hasInlineChips ? inlineSegments : undefined,
    })
    if (wireText !== displayText) {
      // Send enriched attachment context on wire while keeping the bubble clean.
      const prevContent = pushed.content
      pushed.content = wireText
      try {
        await runAssistantLoop(ctx, extraCourseIds)
      } finally {
        pushed.content = prevContent
        persist()
      }
      return
    }
    await runAssistantLoop(ctx, extraCourseIds)
  }

  function markAttachmentsSaved(msgId: string, courseId: string, paths: string[]) {
    const msg = activeThread.value.messages.find((m) => m.id === msgId)
    if (!msg?.attachments?.length) return
    msg.attachments = msg.attachments.map((a) => ({
      ...a,
      savedCourse: courseId,
      savedPaths: paths,
    }))
    persist()
  }

  async function approveProposal(proposalId: string, ctx: ActionContext) {
    const msg = activeThread.value.messages.find((m) => m.proposal?.id === proposalId)
    const prop = msg?.proposal
    if (!msg || !prop || prop.status !== 'pending' || streaming.value) return
    prop.status = 'approved'
    persist()

    for (const step of prop.steps) {
      if (!step.selected) {
        pushMessage({
          id: uid('t'),
          role: 'tool',
          content: JSON.stringify({ skipped: true, reason: 'Unchecked by learner.' }),
          toolCallId: step.id,
          toolName: step.name,
          at: new Date().toISOString(),
        })
        continue
      }
      const res = await executeToolCall(step.name, step.arguments, ctx)
      const logId = uid('tl')
      msg.toolLogs = [
        ...(msg.toolLogs ?? []),
        {
          id: logId,
          name: step.name,
          tier: 2,
          ok: res.ok,
          summary: res.summary,
          error: res.error,
          argsPreview: previewText(step.arguments, 800),
          outputPreview: previewText(res.output, 1000),
          canUndo: false,
        },
      ]
      pushMessage({
        id: uid('t'),
        role: 'tool',
        content: res.output,
        toolCallId: step.id,
        toolName: step.name,
        at: new Date().toISOString(),
      })
    }
    persist()
  }

  function cancelProposal(proposalId: string) {
    const msg = activeThread.value.messages.find((m) => m.proposal?.id === proposalId)
    const prop = msg?.proposal
    if (!msg || !prop || prop.status !== 'pending') return
    prop.status = 'cancelled'
    for (const step of prop.steps) {
      pushMessage({
        id: uid('t'),
        role: 'tool',
        content: JSON.stringify({ cancelled: true, reason: 'Declined by learner.' }),
        toolCallId: step.id,
        toolName: step.name,
        at: new Date().toISOString(),
      })
    }
    persist()
  }

  function reloadFromSession() {
    const loaded = readThreads()
    threads.value = loaded
    activeThreadId.value = loaded[0]!.id
  }

  return {
    threads,
    activeThreadId,
    activeThread,
    messages,
    visibleMessages,
    selectedProvider,
    selectedModel,
    effectiveTarget,
    expanded,
    streaming,
    streamStartedAt,
    error,
    lastUsage,
    hasPendingProposal,
    setTarget,
    toggleExpanded,
    newThread,
    switchThread,
    deleteThread,
    sendMessage,
    markAttachmentsSaved,
    approveProposal,
    cancelProposal,
    canUndo,
    runUndo,
    stop,
    clearChat,
    reloadFromSession,
  }
})
