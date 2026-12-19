// Ephemeral proactive assistant chat store.
// Strictly persisted in browser sessionStorage (`carrel.assistant.chat`, max 24 messages / 50 KB).
// Never writes to the learner's library folder.
import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { streamChatTurn } from '~/api/client'
import type { ChatToolCall, ChatUsage, ChatWireMessage } from '~/api/types'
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
export const CHAT_MAX_MESSAGES = 24
export const CHAT_MAX_BYTES = 50 * 1024
export const CHAT_MAX_AUTO_HOPS = 5

export interface ChatToolLog {
  id: string
  name: string
  tier: ActionTier
  ok: boolean
  summary?: string
  error?: string
  canUndo?: boolean
  undone?: boolean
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

export interface ChatMessage {
  id: string
  role: 'user' | 'assistant' | 'tool'
  content: string
  at: string
  toolCalls?: ChatToolCall[]
  toolCallId?: string
  toolName?: string
  toolLogs?: ChatToolLog[]
  proposal?: ChatProposal
  usage?: ChatUsage
}

let msgSeq = 0
const uid = (prefix: string) => `${prefix}_${Date.now()}_${++msgSeq}`
// Runtime-only undo handlers (functions cannot be serialized to sessionStorage).
const undoHandlers = new Map<string, () => Promise<void>>()

function byteLength(s: string): number {
  if (typeof TextEncoder !== 'undefined') return new TextEncoder().encode(s).length
  return s.length * 2
}

/** Enforce both 24-message cap and 50 KB serialized byte cap, keeping newest messages. */
export function trimChatHistory(list: ChatMessage[]): ChatMessage[] {
  let out = list.length > CHAT_MAX_MESSAGES ? list.slice(-CHAT_MAX_MESSAGES) : [...list]
  while (out.length > 0 && byteLength(JSON.stringify(out)) > CHAT_MAX_BYTES) {
    out = out.slice(1)
  }
  return out
}

function readSession(): ChatMessage[] {
  if (typeof window === 'undefined' || !window.sessionStorage) return []
  try {
    const raw = window.sessionStorage.getItem(CHAT_STORAGE_KEY)
    if (!raw) return []
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    return trimChatHistory(parsed as ChatMessage[])
  } catch {
    return []
  }
}

function writeSession(list: ChatMessage[]) {
  if (typeof window === 'undefined' || !window.sessionStorage) return
  try {
    const trimmed = trimChatHistory(list)
    window.sessionStorage.setItem(CHAT_STORAGE_KEY, JSON.stringify(trimmed))
  } catch {
    /* sessionStorage quota exceeded or disabled */
  }
}

function toWireMessages(list: ChatMessage[]): ChatWireMessage[] {
  return list.map((m) => {
    const base: ChatWireMessage = { role: m.role, content: m.content }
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

export const useChatStore = defineStore('chat', () => {
  const messages = ref<ChatMessage[]>(readSession())
  const streaming = ref(false)
  const error = ref<string | null>(null)
  const lastUsage = ref<ChatUsage | null>(null)
  let abortCtrl: AbortController | null = null

  const hasPendingProposal = computed(() =>
    messages.value.some((m) => m.proposal?.status === 'pending'),
  )
  const visibleMessages = computed(() =>
    messages.value.filter((m) => m.role !== 'tool'),
  )

  function persist() {
    messages.value = trimChatHistory(messages.value)
    writeSession(messages.value)
  }

  function pushMessage(msg: ChatMessage) {
    messages.value.push(msg)
    persist()
    return messages.value[messages.value.length - 1]!
  }

  function clearChat() {
    stop()
    messages.value = []
    error.value = null
    lastUsage.value = null
    undoHandlers.clear()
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
  }

  function canUndo(logId: string): boolean {
    return undoHandlers.has(logId)
  }

  async function runUndo(logId: string) {
    const fn = undoHandlers.get(logId)
    if (!fn) return
    await fn()
    undoHandlers.delete(logId)
    for (const m of messages.value) {
      const log = m.toolLogs?.find((l) => l.id === logId)
      if (log) {
        log.undone = true
        log.canUndo = false
      }
    }
    persist()
  }

  async function runAssistantLoop(ctx: ActionContext) {
    const appStore = useAppStore()
    const lib = useLibraryStore()
    const jobs = useJobsStore()
    const ui = useUiStore()

    streaming.value = true
    error.value = null
    abortCtrl = new AbortController()

    try {
      for (let hop = 0; hop < CHAT_MAX_AUTO_HOPS; hop++) {
        const snapshot = buildContextSnapshot({
          routeName: String(ctx.routeName ?? ''),
          activeCourseId: ctx.activeCourseId ?? null,
          deviceScope: getEffectiveScope(ctx),
          info: appStore.info,
          courses: lib.cards,
          jobs: jobs.jobList,
        })
        const tools = getToolDefinitions({
          ...ctx,
          activeExamInProgress: ctx.activeExamInProgress ?? ui.activeExamInProgress,
        })

        const assistantMsg = pushMessage({
          id: uid('a'),
          role: 'assistant',
          content: '',
          at: new Date().toISOString(),
          toolCalls: [],
          toolLogs: [],
        })

        const receivedCalls: ChatToolCall[] = []
        let streamErr: string | null = null

        await streamChatTurn(
          {
            messages: toWireMessages(messages.value.slice(0, -1)),
            context: snapshot,
            tools,
            provider: appStore.info?.settings.provider,
            model: appStore.info?.settings.model || undefined,
          },
          (ev) => {
            if (ev.type === 'delta') {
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
            } else if (ev.type === 'error') {
              streamErr = ev.message
            }
          },
          abortCtrl.signal,
        )

        if (streamErr) {
          error.value = streamErr
          if (!assistantMsg.content && !receivedCalls.length) {
            messages.value = messages.value.filter((m) => m.id !== assistantMsg.id)
          }
          persist()
          return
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
            // Execute through gate to get uniform refusal message.
            autoCalls.push(tc)
          } else if (tier === 2) {
            // Tier 2 ALWAYS pauses for mandatory human click — NEVER auto-run.
            approvalCalls.push(tc)
          } else {
            autoCalls.push(tc)
          }
        }

        // Execute Tier 0 / Tier 1 / blocked calls immediately.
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
              canUndo: Boolean(res.undo && tier === 1 && res.ok),
              undone: false,
            },
          ]
          pushMessage({
            id: uid('t'),
            role: 'tool',
            content: res.output,
            toolCallId: tc.id,
            toolName: tc.name,
            at: new Date().toISOString(),
          })
        }

        if (approvalCalls.length) {
          // Pause loop and attach a Proposal Card for explicit human approval.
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
      if (e instanceof Error && e.name === 'AbortError') return
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      streaming.value = false
      abortCtrl = null
      persist()
    }
  }

  async function sendMessage(text: string, ctx: ActionContext) {
    const clean = text.trim()
    if (!clean || streaming.value) return
    pushMessage({
      id: uid('u'),
      role: 'user',
      content: clean,
      at: new Date().toISOString(),
    })
    await runAssistantLoop(ctx)
  }

  async function approveProposal(proposalId: string, ctx: ActionContext) {
    const msg = messages.value.find((m) => m.proposal?.id === proposalId)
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
    const msg = messages.value.find((m) => m.proposal?.id === proposalId)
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
    messages.value = readSession()
  }

  return {
    messages,
    visibleMessages,
    streaming,
    error,
    lastUsage,
    hasPendingProposal,
    sendMessage,
    approveProposal,
    cancelProposal,
    canUndo,
    runUndo,
    stop,
    clearChat,
    reloadFromSession,
  }
})
