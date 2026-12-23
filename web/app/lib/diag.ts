import type { App } from 'vue'

export interface ClientErrorPayload {
  kind: 'vue' | 'window' | 'unhandledrejection' | 'api' | 'diagram' | 'pwa'
  message: string
  url?: string
  stack?: string
  request_id?: string
}

const DEDUPE_WINDOW_MS = 15_000
const RATE_WINDOW_MS = 60_000
const MAX_REPORTS_PER_MINUTE = 15

const recentKeys = new Map<string, number>()
let sentTimestamps: number[] = []

function shouldSend(key: string, now: number): boolean {
  const prev = recentKeys.get(key)
  if (prev !== undefined && now - prev < DEDUPE_WINDOW_MS) {
    return false
  }
  // Prune stale dedupe keys occasionally
  if (recentKeys.size > 100) {
    for (const [k, ts] of recentKeys) {
      if (now - ts >= DEDUPE_WINDOW_MS) recentKeys.delete(k)
    }
  }
  sentTimestamps = sentTimestamps.filter((ts) => now - ts < RATE_WINDOW_MS)
  if (sentTimestamps.length >= MAX_REPORTS_PER_MINUTE) {
    return false
  }
  recentKeys.set(key, now)
  sentTimestamps.push(now)
  return true
}

export function reportClientError(payload: ClientErrorPayload): void {
  const redact = (s: string) => s.replace(/([?&]code=)[^&#\s]*/gi, '$1[redacted]')
  payload = { ...payload, message: redact(payload.message), stack: payload.stack && redact(payload.stack) }
  console.error('[carrel:diag]', payload.kind, payload.message, payload.request_id || '')

  const now = Date.now()
  const key = `${payload.kind}:${payload.message}`
  if (!shouldSend(key, now)) {
    return
  }

  const body: ClientErrorPayload = {
    kind: payload.kind,
    message: payload.message,
    url: redact(payload.url ?? (typeof window !== 'undefined' ? window.location.href : '')),
    stack: payload.stack,
    request_id: payload.request_id,
  }

  try {
    void fetch('api/debug/client-error', {
      method: 'POST',
      headers: {
        'X-Carrel': '1',
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(body),
      keepalive: true,
    }).catch(() => {
      // Swallow telemetry network failures silently.
    })
  } catch {
    // Swallow synchronous fetch errors silently.
  }
}

export function installDiagnostics(app: App): void {
  app.config.errorHandler = (err, instance, info) => {
    const opts = instance?.$options as { name?: string; __name?: string } | undefined
    const comp = opts?.name || opts?.__name
    const errMsg = err instanceof Error ? err.message : String(err)
    const prefix = [comp, info].filter(Boolean).join(' ')
    const message = prefix ? `[${prefix}] ${errMsg}` : errMsg
    const stack = err instanceof Error ? err.stack : undefined
    reportClientError({ kind: 'vue', message, stack })
  }

  if (typeof window !== 'undefined') {
    window.addEventListener('error', (ev) => {
      const err = ev.error
      const message = ev.message || (err instanceof Error ? err.message : 'Window error')
      const stack = err instanceof Error ? err.stack : undefined
      reportClientError({
        kind: 'window',
        message,
        url: ev.filename || window.location.href,
        stack,
      })
    })

    window.addEventListener('unhandledrejection', (ev) => {
      const reason = ev.reason
      const message = reason instanceof Error ? reason.message : String(reason)
      const stack = reason instanceof Error ? reason.stack : undefined
      reportClientError({
        kind: 'unhandledrejection',
        message,
        stack,
      })
    })
  }
}
