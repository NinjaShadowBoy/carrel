import { reactive } from 'vue'
import type { DependentRef } from './types'

export interface ApiErrorExtra {
  code?: string
  hint?: string
  dependents?: DependentRef[]
}

export class ApiError extends Error {
  status: number
  requestId?: string
  code?: string
  hint?: string
  dependents?: DependentRef[]
  constructor(status: number, message: string, requestId?: string, extra?: ApiErrorExtra) {
    super(message)
    this.status = status
    this.requestId = requestId
    this.code = extra?.code
    this.hint = extra?.hint
    this.dependents = extra?.dependents
    this.name = 'ApiError'
  }
}

/** offline: last answer came from SW cache or browser reports offline. */
export const net = reactive({ offline: false, browserOffline: false })
if (typeof window !== 'undefined') {
  net.browserOffline = typeof navigator !== 'undefined' && navigator.onLine === false
  window.addEventListener('online', () => {
    net.browserOffline = false
    net.offline = false
  })
  window.addEventListener('offline', () => {
    net.browserOffline = true
  })
}
