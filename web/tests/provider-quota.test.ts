import { cleanup, fireEvent, render, waitFor } from '@testing-library/vue'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { api } from '~/api/client'
import type { AppInfo } from '~/api/types'
import ProviderSetup from '~/components/ProviderSetup.vue'
import { i18n } from '~/i18n'
import { app } from '~/stores/app'

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

it('loads observed quota on mount and starts a provider quota check only after a click', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  app.info = {
    providers: [
      { id: 'claude', name: 'Claude Code', available: true, models: [] },
      { id: 'codex', name: 'Codex', available: true, models: [] },
      { id: 'cursor', name: 'Cursor', available: true, models: [] },
      { id: 'opencode', name: 'OpenCode', available: true, models: [] },
    ],
  } as AppInfo
  const getQuotas = vi.spyOn(api, 'providerQuotas').mockImplementation(async () => ({
    claude: [{ id: 'five_hour', remaining_percent: 67, observed_at: 1700000000 }],
  }))
  const refresh = vi.spyOn(api, 'refreshProviderQuota')
    .mockResolvedValueOnce([{ id: 'codex:primary', duration_minutes: 300, remaining_percent: 24, observed_at: 1700000000 }])
    .mockResolvedValueOnce([])
    .mockResolvedValueOnce([{ id: 'go_weekly', remaining_percent: 66, observed_at: 1700000000 }])
  const view = render(ProviderSetup, {
    props: { modelValue: 'codex' },
    global: {
      plugins: [pinia, i18n],
      stubs: {
        ProviderIcon: true,
        UButton: { template: '<button><slot /></button>' },
      },
    },
  })

  await view.findByText(/5-hour limit: 67% remaining/)
  expect(getQuotas).toHaveBeenCalledTimes(1)
  expect(refresh).not.toHaveBeenCalled()
  expect(view.getByText('Subscription quota unavailable.')).toBeTruthy()

  await fireEvent.click(view.getByRole('button', { name: 'Check quota' }))
  await view.findByText(/5 hours: 24% remaining/)
  expect(refresh).toHaveBeenCalledExactlyOnceWith('codex')
  await fireEvent.click(view.getByRole('button', { name: 'Check quota' }))
  await waitFor(() => {
    expect(view.queryByText(/5 hours: 24% remaining/)).toBeNull()
    expect(view.getAllByText('Subscription quota unavailable.')).toHaveLength(2)
  })
  await fireEvent.click(view.getByRole('button', { name: 'Check Go quota' }))
  await view.findByText(/Go weekly limit: 66% remaining/)
  expect(refresh).toHaveBeenLastCalledWith('opencode')
  getQuotas.mockResolvedValueOnce({
    opencode: [{ id: 'alternate', name: 'Team plan', remaining_percent: 36, observed_at: 1700000000 }],
  })
  refresh.mockResolvedValueOnce([])
  await fireEvent.click(view.getByRole('button', { name: 'Check Go quota' }))
  await view.findByText(/Team plan: 36% remaining/)
})
