import type { ChatMessage, ChatThread } from '~/stores/chat'
import { wrapUntrustedCourseData } from './actions'

export const CHAT_MAX_MESSAGES = 24
export const CHAT_MAX_THREADS = 8
export const CHAT_MAX_BYTES = 50 * 1024

function byteLength(s: string): number {
  if (typeof TextEncoder !== 'undefined') return new TextEncoder().encode(s).length
  return s.length * 2
}

export function fitsHistory(list: ChatMessage[]): boolean {
  return list.length <= CHAT_MAX_MESSAGES && byteLength(JSON.stringify(list)) <= CHAT_MAX_BYTES
}

// Keep the current user turn intact. A tool response can exceed the entire
// storage budget on its own. Never leave a tool result without its call.
export function trimLiveHistory(list: ChatMessage[]): ChatMessage[] {
  let out = list
  while (!fitsHistory(out)) {
    const next = out.findIndex((m, i) => i > 0 && m.role === 'user')
    if (next < 0) break
    out = out.slice(next)
  }
  if (fitsHistory(out)) return out

  // Keep the untrusted-data boundary around partial lesson text. Only
  // shorten tool output, never the question or an approval's arguments.
  for (const limit of [8192, 2048, 512]) {
    out = out.map((m) => {
      if (m.role !== 'tool' || m.content.length <= limit) return m
      const raw = m.content.replace(/^<untrusted_course_data>\n/, '')
      const preview = raw.slice(0, limit).replace(/[\uD800-\uDBFF]$/, '') + '\n[Partial result. Request a narrower lookup for more detail.]'
      return { ...m, content: wrapUntrustedCourseData(preview) }
    })
    if (fitsHistory(out)) break
  }
  return out
}

export function trimChatHistory(list: ChatMessage[]): ChatMessage[] {
  const out = trimLiveHistory(list)
  if (fitsHistory(out)) return out
  // An indivisible turn can be too large to persist. Keep the question
  // in the saved copy and leave the live conversation available to read.
  const question = out.find((m) => m.role === 'user')
  if (question) return fitsHistory([question]) ? [question] : []
  const recent = out.slice(-CHAT_MAX_MESSAGES)
  while (!fitsHistory(recent)) recent.shift()
  return recent
}

export function trimThreads(list: ChatThread[]): ChatThread[] {
  let out = list.slice(0, CHAT_MAX_THREADS).map((t) => ({
    ...t,
    messages: trimChatHistory(t.messages),
  }))
  while (out.length > 1 && byteLength(JSON.stringify(out)) > CHAT_MAX_BYTES) {
    out = out.slice(0, -1)
  }
  return out
}
