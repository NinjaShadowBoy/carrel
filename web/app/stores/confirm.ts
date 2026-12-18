import type { ApiError } from '~/api/client'
import type { DependentRef } from '~/api/types'
import { i18n } from '~/i18n'
import { useUiStore, type ConfirmRequest } from './ui'

export function confirmDialog(req: ConfirmRequest | string): Promise<boolean> {
  return useUiStore().confirmDialog(req)
}

function summarizeDependents(deps: DependentRef[]): string {
  const max = 6
  const lines = deps.slice(0, max).map((d) => `• ${d.label || d.id}`)
  if (deps.length > max) {
    lines.push(i18n.global.t('lifecycle.andMore', { n: deps.length - max }))
  }
  return lines.join('\n')
}

export function confirmDependents(label: string, err: ApiError): Promise<boolean> {
  const t = i18n.global.t
  const deps = err.dependents ?? []
  const count = deps.length
  return confirmDialog({
    title: t('lifecycle.hasDependentsTitle', { label }),
    description: `${err.message}\n${summarizeDependents(deps)}`,
    confirmLabel: t('lifecycle.deleteAnyway', { n: count }, count),
    danger: true,
  })
}
