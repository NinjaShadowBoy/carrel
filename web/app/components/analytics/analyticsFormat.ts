import { fmtCompact, fmtNumber } from '~/lib/format'

export const SERIES_COLORS = [
  'var(--diag-cat-1)',
  'var(--diag-cat-2)',
  'var(--diag-cat-3)',
  'var(--diag-cat-4)',
  'var(--diag-cat-5)',
  'var(--diag-cat-6)',
] as const

export function seriesColor(index: number): string {
  return SERIES_COLORS[index % SERIES_COLORS.length]!
}

export function todayIso(): string {
  const d = new Date()
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

export function daysAgoIso(days: number): string {
  const d = new Date()
  d.setDate(d.getDate() - days)
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

export function fmtUsd(value: number, digits?: number): string {
  const d = digits ?? (value > 0 && value < 0.01 ? 4 : value < 1 ? 3 : 2)
  return '$' + fmtNumber(value, d)
}

export function fmtDurationMs(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return '0s'
  const totalSec = ms / 1000
  if (totalSec < 60) return `${fmtNumber(totalSec, totalSec < 10 ? 1 : 0)}s`
  const totalMin = totalSec / 60
  if (totalMin < 60) return `${fmtNumber(totalMin, totalMin < 10 ? 1 : 0)}m`
  const h = Math.floor(totalMin / 60)
  const m = Math.round(totalMin % 60)
  return m > 0 ? `${h}h ${m}m` : `${h}h`
}

export function fmtDurationMin(min: number): string {
  return fmtDurationMs(min * 60_000)
}

export function fmtPercent(ratio: number | null | undefined, digits = 0): string {
  if (ratio == null || !Number.isFinite(ratio)) return '—'
  return `${fmtNumber(ratio * 100, digits)}%`
}

export function fmtTokensShort(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return '0'
  return fmtCompact(Math.round(n))
}

export interface DeltaInfo {
  label: string
  direction: 'up' | 'down' | 'flat'
  pct: number
}

/** Computes a signed percentage delta comparing current vs previous window. */
export function computeDelta(
  current: number | null | undefined,
  previous: number | null | undefined,
): DeltaInfo | null {
  if (current == null || previous == null) return null
  if (!Number.isFinite(current) || !Number.isFinite(previous)) return null
  if (previous <= 0) return null
  const pct = ((current - previous) / previous) * 100
  if (Math.abs(pct) < 0.5) return { label: '0%', direction: 'flat', pct: 0 }
  const sign = pct > 0 ? '+' : '−'
  const abs = Math.abs(pct)
  const formatted = abs >= 100 ? fmtNumber(abs, 0) : fmtNumber(abs, abs < 10 ? 1 : 0)
  return {
    label: `${sign}${formatted}%`,
    direction: pct > 0 ? 'up' : 'down',
    pct,
  }
}

export function shortDateLabel(iso: string, locale: string): string {
  const raw = iso.length === 10 ? `${iso}T12:00:00` : iso
  const d = new Date(raw)
  if (Number.isNaN(d.getTime())) return iso
  return new Intl.DateTimeFormat(locale === 'fr' ? 'fr-FR' : 'en-GB', {
    day: 'numeric',
    month: 'short',
  }).format(d)
}

export function fullDateLabel(iso: string | number | undefined, locale: string): string {
  if (iso == null || iso === '') return ''
  const raw = typeof iso === 'string' && iso.length === 10 ? `${iso}T12:00:00` : iso
  const d = new Date(raw)
  if (Number.isNaN(d.getTime())) return String(iso)
  return new Intl.DateTimeFormat(locale === 'fr' ? 'fr-FR' : 'en-GB', {
    dateStyle: 'medium',
  }).format(d)
}

export function fmtDays(days: number | null | undefined): string {
  if (days == null || !Number.isFinite(days)) return '—'
  if (days < 1) return `${fmtNumber(days * 24, 0)}h`
  return `${fmtNumber(days, days < 10 ? 1 : 0)}d`
}
