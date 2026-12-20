// Analytics report types for GET /api/analytics and GET /api/learning-analytics.
// Kept out of types.ts: these describe analytics endpoints, not the study model.
import { ApiError, apiUrl, net } from './client'
import type { Text } from './types'

export type AnalyticsGroupBy = 'category' | 'provider' | 'model' | 'course' | 'token'

export interface StatusCounts {
  done: number
  failed: number
  cancelled: number
}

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
  prompt_tokens?: number
  duration_min?: number
  avg_duration_ms?: number
  avg_cost_usd?: number
  avg_tokens?: number
  cache_hit_ratio?: number
  prompt_cache_hit_ratio?: number | null
  status_counts?: StatusCounts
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
  group?: string
  category?: string
  task?: string
  model?: string
  provider?: string
  course?: string
  runs: number
  status_counts?: StatusCounts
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

export interface AnalyticsDailyActivity {
  date: string
  runs: number
  total_tokens: number
  input: number
  output: number
  cache_read: number
  cache_write: number
  cached_output: number
  cost_usd: number
  duration_ms: number
  duration_min: number
  status_counts: StatusCounts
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
  group_by?: AnalyticsGroupBy | string
  prompt_cache_hit_ratio?: number | null
  totals: AnalyticsUsage
  prev_totals?: AnalyticsUsage | null
  by_category: Record<string, AnalyticsUsage>
  by_task: Record<string, AnalyticsUsage>
  by_model: Record<string, AnalyticsUsage>
  by_provider: Record<string, AnalyticsUsage>
  by_course: Record<string, AnalyticsUsage>
  by_status?: Record<string, AnalyticsUsage>
  by_tier?: Record<string, AnalyticsUsage>
  daily_activity?: AnalyticsDailyActivity[]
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
  group_by?: AnalyticsGroupBy
}

export const ANALYTICS_CATEGORIES = ['question', 'lesson', 'course', 'exam', 'digest'] as const

// ---------------------------------------------------------------------------
// GET /api/learning-analytics
// ---------------------------------------------------------------------------

export interface LearningCourseRef {
  id: string
  title: string
}

export interface LearningOverview {
  due_today: number
  overdue: number
  new_cards: number
  mature_cards: number
  total_concepts: number
  mean_retrievability: number | null
  median_stability: number | null
  active_streak_days: number
  lessons_done: number
  lessons_total: number
  attempts_finished: number
  mean_score_on20: number | null
}

export interface ForecastDay {
  date: string
  due: number
  overdue: number
}

export interface HistogramBin {
  label: string
  count: number
}

export interface CalibrationBucket {
  n: number
  mean: number
}

export interface LearningAttemptPoint {
  course: string
  id: string
  date: string
  kind: string
  mode: string
  score_on20: number
  pts: number
  max: number
}

export interface LearningActivityDay {
  date: string
  reviews: number
  lessons_opened: number
  lessons_completed: number
  quiz_answers: number
  total: number
}

export interface LearningWeakConcept {
  course: string
  concept: string
  title: Text
  topic: string
  lapses: number
  confident_error: boolean
  retrievability?: number
  stability?: number
  difficulty?: number
  due?: string
  lesson_id?: string
}

export interface LearningAnalyticsReport {
  generated_at: string
  days: number
  overview: LearningOverview
  forecast: ForecastDay[]
  stability_bins: HistogramBin[]
  difficulty_bins: HistogramBin[]
  calibration: Record<string, CalibrationBucket>
  attempts: LearningAttemptPoint[]
  activity: LearningActivityDay[]
  weak_concepts: LearningWeakConcept[]
  courses: LearningCourseRef[]
}

export interface LearningAnalyticsQuery {
  course?: string
  days?: number
}

/** Read-only cross-course FSRS and study analytics (`GET /api/learning-analytics`). */
export async function getLearningAnalytics(
  params: LearningAnalyticsQuery = {},
): Promise<LearningAnalyticsReport> {
  const q: string[] = []
  if (params.course) q.push(`course=${encodeURIComponent(params.course)}`)
  if (params.days != null) q.push(`days=${encodeURIComponent(String(params.days))}`)
  const path = `learning-analytics${q.length ? `?${q.join('&')}` : ''}`
  const res = await fetch(apiUrl(path), { headers: { Accept: 'application/json' } })
  const reqId = res.headers.get('X-Request-Id') ?? undefined
  net.offline = res.headers.get('X-Carrel-Offline') === '1'
  const text = await res.text()
  let data: unknown = null
  if (text) {
    try {
      data = JSON.parse(text)
    } catch {
      data = text
    }
  }
  if (!res.ok) {
    const obj = data && typeof data === 'object' ? (data as Record<string, unknown>) : null
    const code = typeof obj?.code === 'string' ? obj.code : undefined
    const hint = typeof obj?.hint === 'string' ? obj.hint : undefined
    const msg =
      (typeof obj?.message === 'string' && obj.message) ||
      (typeof obj?.error === 'string' && obj.error) ||
      res.statusText ||
      `HTTP ${res.status}`
    throw new ApiError(res.status, msg, reqId, { code, hint })
  }
  return data as LearningAnalyticsReport
}
