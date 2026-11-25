// Analytics report types and the small helpers the mock API uses to build one.
// Kept out of types.ts: these describe GET /api/analytics, not the study model.

export interface AnalyticsUsage {
  input?: number
  output?: number
  cache_read?: number
  cache_write?: number
  cached_output?: number
  turns?: number
  llm_trips?: number
  tool_calls?: number
  duration_ms?: number
  cost_usd?: number
  cost_estimated?: boolean
  diagrams_rendered?: number
  diagrams_redrawn?: number
  lessons_in_syllabus?: number
  jobs?: number
  total_tokens?: number
  duration_min?: number
  avg_duration_ms?: number
  avg_cost_usd?: number
  avg_tokens?: number
  cache_hit_ratio?: number
}

export interface AnalyticsEvent {
  id: string
  job_id?: string
  timestamp: string
  started?: string
  finished?: string
  task: string
  category: 'question' | 'lesson' | 'course' | 'exam' | 'digest' | 'other' | string
  status: string
  course?: string
  lesson?: string
  provider?: string
  model?: string
  tier?: string
  duration_ms: number
  llm_trips: number
  turns: number
  tool_calls: number
  input: number
  output: number
  cache_read: number
  cache_write: number
  cached_output: number
  total_tokens: number
  cost_usd: number
  cost_estimated?: boolean
  diagrams_rendered: number
  diagrams_redrawn: number
  lessons_in_syllabus: number
}

export interface AnalyticsBucket {
  bucket: string
  timestamp: string
  category?: string
  task?: string
  model?: string
  provider?: string
  course?: string
  runs: number
  duration_ms: number
  duration_min: number
  cost_usd: number
  total_tokens: number
  input: number
  output: number
  cache_read: number
  cache_write: number
  cached_output: number
  llm_trips: number
  tool_calls: number
  diagrams_rendered: number
  diagrams_redrawn: number
  lessons_in_syllabus: number
}

export interface AnalyticsFacets {
  courses: string[]
  tasks: string[]
  categories: string[]
  providers: string[]
  models: string[]
}

export interface AnalyticsReport {
  generated_at: string
  totals: AnalyticsUsage
  by_category: Record<string, AnalyticsUsage>
  by_task: Record<string, AnalyticsUsage>
  by_model: Record<string, AnalyticsUsage>
  by_provider: Record<string, AnalyticsUsage>
  by_course: Record<string, AnalyticsUsage>
  series: AnalyticsBucket[]
  events: AnalyticsEvent[]
  facets: AnalyticsFacets
}

export interface AnalyticsQuery {
  course?: string
  category?: string
  task?: string
  provider?: string
  model?: string
  from?: string
  to?: string
  bucket?: 'run' | 'day' | 'week'
}

export const ANALYTICS_CATEGORIES = ['question', 'lesson', 'course', 'exam', 'digest'] as const

const SUM_KEYS = [
  'input', 'output', 'cache_read', 'cache_write', 'cached_output', 'turns', 'llm_trips',
  'tool_calls', 'duration_ms', 'cost_usd', 'diagrams_rendered', 'diagrams_redrawn', 'lessons_in_syllabus',
] as const

export function analyticsTotals(events: AnalyticsEvent[]): AnalyticsUsage {
  const acc: Record<string, number> = {}
  for (const e of events) for (const k of SUM_KEYS) acc[k] = (acc[k] ?? 0) + e[k]
  const total: AnalyticsUsage = { jobs: events.length }
  Object.assign(total, acc)
  const n = events.length || 1
  total.total_tokens = (total.input ?? 0) + (total.output ?? 0) + (total.cache_read ?? 0) + (total.cached_output ?? 0)
  total.duration_min = (total.duration_ms ?? 0) / 60000
  total.avg_duration_ms = (total.duration_ms ?? 0) / n
  total.avg_cost_usd = (total.cost_usd ?? 0) / n
  total.avg_tokens = (total.total_tokens ?? 0) / n
  total.cache_hit_ratio = total.total_tokens ? ((total.cache_read ?? 0) + (total.cached_output ?? 0)) / total.total_tokens : 0
  total.cost_estimated = events.some((e) => e.cost_estimated)
  return total
}

export function filterAnalytics(events: AnalyticsEvent[], q: AnalyticsQuery): AnalyticsEvent[] {
  return events.filter((e) =>
    (!q.course || e.course === q.course) &&
    (!q.category || e.category === q.category) &&
    (!q.task || e.task === q.task) &&
    (!q.provider || e.provider === q.provider) &&
    (!q.model || e.model === q.model) &&
    (!q.from || e.timestamp.slice(0, 10) >= q.from) &&
    (!q.to || e.timestamp.slice(0, 10) <= q.to))
}

/** Buckets carry a category when the backend groups its series. The chart
 * overlays those; an ungrouped series is drawn as one total line. */
export function analyticsBuckets(events: AnalyticsEvent[], bucket = 'day'): AnalyticsBucket[] {
  const keyOf = (ts: string) => {
    if (bucket === 'run') return ts
    if (bucket === 'week') {
      const d = new Date(ts)
      d.setUTCDate(d.getUTCDate() - ((d.getUTCDay() + 6) % 7))
      return d.toISOString().slice(0, 10)
    }
    return ts.slice(0, 10)
  }
  const groups = new Map<string, AnalyticsEvent[]>()
  for (const e of events) {
    const key = `${keyOf(e.timestamp)}|${bucket === 'run' ? '' : e.category}`
    const list = groups.get(key) ?? []
    list.push(e)
    groups.set(key, list)
  }
  return [...groups.entries()]
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([key, list]) => {
      const t = analyticsTotals(list)
      const first = list[0]!
      const at = key.split('|')[0]!
      return {
        bucket: at, timestamp: at.length === 10 ? `${at}T00:00:00Z` : at,
        category: bucket === 'run' ? undefined : first.category,
        task: bucket === 'run' ? first.task : undefined,
        model: first.model, provider: first.provider, course: first.course,
        runs: list.length, duration_ms: t.duration_ms ?? 0, duration_min: t.duration_min ?? 0,
        cost_usd: t.cost_usd ?? 0, total_tokens: t.total_tokens ?? 0,
        input: t.input ?? 0, output: t.output ?? 0, cache_read: t.cache_read ?? 0,
        cache_write: t.cache_write ?? 0, cached_output: t.cached_output ?? 0,
        llm_trips: t.llm_trips ?? 0, tool_calls: t.tool_calls ?? 0,
        diagrams_rendered: t.diagrams_rendered ?? 0, diagrams_redrawn: t.diagrams_redrawn ?? 0,
        lessons_in_syllabus: t.lessons_in_syllabus ?? 0,
      }
    })
}

export function buildAnalyticsReport(events: AnalyticsEvent[], q: AnalyticsQuery): AnalyticsReport {
  const groupBy = (key: 'category' | 'task' | 'model' | 'provider' | 'course') => {
    const groups = new Map<string, AnalyticsEvent[]>()
    for (const e of events) {
      const name = e[key] || 'other'
      const list = groups.get(name) ?? []
      list.push(e)
      groups.set(name, list)
    }
    const out: Record<string, AnalyticsUsage> = {}
    for (const [name, list] of groups) out[name] = analyticsTotals(list)
    return out
  }
  const unique = (key: 'course' | 'task' | 'category' | 'provider' | 'model') =>
    [...new Set(events.map((e) => e[key]).filter((v): v is string => !!v))].sort()
  return {
    generated_at: new Date().toISOString(),
    totals: analyticsTotals(events),
    by_category: groupBy('category'), by_task: groupBy('task'), by_model: groupBy('model'),
    by_provider: groupBy('provider'), by_course: groupBy('course'),
    series: analyticsBuckets(events, q.bucket ?? 'day'),
    events,
    facets: {
      courses: unique('course'), tasks: unique('task'), categories: unique('category'),
      providers: unique('provider'), models: unique('model'),
    },
  }
}
