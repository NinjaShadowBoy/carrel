import type { Router } from 'vue-router'
import type { ActionTier, EffectiveScope, ToolName } from './actions'

export interface ActionContext {
  router: Router
  routeName?: string | symbol | null
  activeCourseId?: string | null
  activeExamInProgress?: boolean
  scope?: EffectiveScope
}

export interface ActionResult {
  ok: boolean
  output: string
  summary?: string
  undo?: () => Promise<void>
  error?: string
}

export interface ToolProposalMeta {
  name: ToolName
  tier: ActionTier
  title: string
  detail?: string
  danger: boolean
  providerMeta?: string
}

export interface PaletteActionEntry {
  value: string
  group: 'course' | 'nav' | 'action'
  labelKey: string
  icon: string
  tool: ToolName
  args: Record<string, unknown>
}

export interface ActionSpec {
  name: ToolName
  tier: ActionTier
  description: string
  parameters: Record<string, unknown>
  run: (args: Record<string, unknown>, ctx: ActionContext) => Promise<ActionResult>
}
