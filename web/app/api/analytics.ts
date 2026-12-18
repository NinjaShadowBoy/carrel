// Analytics report types for GET /api/analytics.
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
