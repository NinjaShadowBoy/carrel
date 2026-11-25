import { i18n } from '../i18n'
import type { Usage } from '../api/types'

const loc = () => (i18n.global.locale.value === 'fr' ? 'fr-FR' : 'en-GB')

export function fmtDate(iso: string | null | undefined, style: 'date' | 'datetime' | 'short' = 'datetime'): string {
  if (!iso) return ''
  const d = new Date(iso.length === 10 ? iso + 'T12:00:00' : iso)
  if (Number.isNaN(d.getTime())) return iso
  const opts: Intl.DateTimeFormatOptions =
    style === 'date'
      ? { dateStyle: 'medium' }
      : style === 'short'
        ? { day: 'numeric', month: 'short' }
        : { dateStyle: 'medium', timeStyle: 'short' }
  return new Intl.DateTimeFormat(loc(), opts).format(d)
}

export function fmtRelative(iso: string | null | undefined): string {
  if (!iso) return ''
  const d = new Date(iso.length === 10 ? iso + 'T12:00:00' : iso)
  const diff = d.getTime() - Date.now()
  const rtf = new Intl.RelativeTimeFormat(loc(), { numeric: 'auto' })
  const abs = Math.abs(diff)
  if (abs < 60_000) return rtf.format(Math.round(diff / 1000), 'second')
  if (abs < 3_600_000) return rtf.format(Math.round(diff / 60_000), 'minute')
  if (abs < 86_400_000) return rtf.format(Math.round(diff / 3_600_000), 'hour')
  if (abs < 30 * 86_400_000) return rtf.format(Math.round(diff / 86_400_000), 'day')
  return fmtDate(iso, 'date')
}

/** Days from today to a YYYY-MM-DD date (negative when past). */
export function daysUntil(day: string): number {
  const d = new Date(day + 'T00:00:00')
  const t = new Date()
  t.setHours(0, 0, 0, 0)
  return Math.round((d.getTime() - t.getTime()) / 86_400_000)
}

export function fmtNumber(n: number, digits = 0): string {
  return new Intl.NumberFormat(loc(), { maximumFractionDigits: digits, minimumFractionDigits: 0 }).format(n)
}

/** Compact token counts: 1234 -> "1.2k", 1234567 -> "1.2M". */
export function fmtCompact(n: number): string {
  if (Math.abs(n) >= 1e6) return fmtNumber(n / 1e6, 1) + 'M'
  if (Math.abs(n) >= 1e3) return fmtNumber(n / 1e3, 1) + 'k'
  return String(n)
}

/** One quiet line for a task's token usage, e.g. "12.3k tokens in, 1.2k out, 4 turns". */
export function fmtUsage(u: Usage): string {
  const t = i18n.global.t
  const parts = [t('jobs.usageTokens', { input: fmtCompact(u.input_tokens), output: fmtCompact(u.output_tokens) })]
  if (u.cache_read_tokens && u.cache_read_tokens > 0) parts.push(t('jobs.usageCached', { n: fmtCompact(u.cache_read_tokens) }))
  if (u.turns && u.turns > 0) parts.push(t('jobs.usageTurns', u.turns))
  if (u.cost_usd && u.cost_usd > 0) parts.push('$' + u.cost_usd.toFixed(2))
  return parts.join(', ')
}

export function fmtPct(x: number): string {
  return new Intl.NumberFormat(loc(), { style: 'percent', maximumFractionDigits: 0 }).format(x)
}

/** m:ss, or h:mm:ss past an hour. */
export function fmtClock(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const ss = String(s % 60).padStart(2, '0')
  return h ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`
}

export function elapsed(from?: string | null, to?: string | null): number {
  if (!from) return 0
  return (to ? new Date(to).getTime() : Date.now()) - new Date(from).getTime()
}
