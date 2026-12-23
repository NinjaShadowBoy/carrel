import type { ChatTurnRequest, ChatWireMessage } from '~/api/types'
import type { ChatMessage, ChatThread } from '~/stores/chat'
import { wrapUntrustedCourseData } from './actions'

// Only the HTTP request is bounded. Keep the full conversation in the UI.
export const REQUEST_BYTES = 64 * 1024
const encoder = new TextEncoder()
const size = (value: unknown) => encoder.encode(JSON.stringify(value)).length

function excerpt(content: string, limit: number) {
  if (content.length <= limit) return content
  const raw = content.replace(/^<untrusted_course_data>\n/, '')
  return wrapUntrustedCourseData(raw.slice(0, limit).replace(/[\uD800-\uDBFF]$/, '')
    + '\n[Partial result. Request a narrower lookup for more detail.]')
}

export function sessionSnapshot(threads: ChatThread[], compact = false) {
  return JSON.stringify(threads.map(thread => ({
    ...thread,
    messages: thread.messages.map(m => {
      if (m.role === 'tool') return { ...m, content: excerpt(m.content, compact ? 512 : 8192) }
      return compact ? { ...m, activities: undefined, thinking: undefined, toolLogs: undefined } : m
    }),
  })))
}

// Budget the exact JSON, including tool definitions and dashboard context.
// Session deltas can consist entirely of tool results. Never drop those or
// break a call/result pair, even when retrying a stale session from scratch.
export function fitRequest(body: ChatTurnRequest): ChatTurnRequest | null {
  if (size(body) <= REQUEST_BYTES) return body
  const latest = body.messages.findLastIndex(m => m.role === 'user')
  const history = body.messages.slice(0, Math.max(0, latest))
    .filter(m => m.role === 'user' || (m.role === 'assistant' && !m.tool_calls?.length))
  const current = body.messages.slice(Math.max(0, latest))
  const withMessages = (messages: ChatWireMessage[]) => ({ ...body, messages })
  for (const limit of [8192, 4096, 2048, 1024, 256]) {
    const turn = current.map(m => m.role === 'tool' ? { ...m, content: excerpt(m.content, limit) } : m)
    const request = withMessages([...history, ...turn])
    if (size(request) <= REQUEST_BYTES) return request
    if (limit !== 256) continue
    // Keep as many recent exchanges as fit, preferring the learner's words.
    const short = history.map(m => m.role === 'assistant' && m.content.length > 512
      ? { ...m, content: m.content.slice(0, 512).replace(/[\uD800-\uDBFF]$/, '') + '…' } : m)
    let remaining = REQUEST_BYTES - size(withMessages(turn))
    if (remaining < 0) return null
    let start = short.length
    while (start && (remaining -= size(short[start - 1]) + 1) >= 0) start--
    while (short[start]?.role === 'assistant') start++
    return withMessages([...short.slice(start), ...turn])
  }
  return null
}

export function toWireMessages(list: ChatMessage[], targetProvider?: string): ChatWireMessage[] {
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
