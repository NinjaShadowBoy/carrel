import { afterEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { fireEvent, render, waitFor } from '@testing-library/vue'
import { createI18n } from 'vue-i18n'
import { api } from '~/api/client'
import type { AppInfo } from '~/api/types'
import { app } from '~/stores/app'
import { useUiStore } from '~/stores/ui'
import { jump } from '~/lib/rewards/butler'
import DailyGoal from '~/components/rewards/DailyGoal.vue'
import en from '~/i18n/en'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function session() {
  const pinia = createPinia()
  setActivePinia(pinia)
  app.info = {
    library: { path: '/test', name: 'Test' }, settings: { ui_lang: 'en', theme: 'system' },
  } as AppInfo
  return pinia
}

describe('study feedback', () => {
  it('plants both shoes before takeoff and compresses on landing', () => {
    expect(jump(.08)).toEqual({ height: 0, bend: 7 })
    expect(jump(.37).height).toBeCloseTo(13)
    expect(jump(.685).height).toBe(0)
    expect(jump(.685).bend).toBeCloseTo(5)
    expect(jump(1).bend).toBeCloseTo(0)
  })

  it('saves the daily target and refreshes the recap when the final answer is persisted', async () => {
    const pinia = session()
    const saved = vi.spyOn(api, 'saveSettings').mockImplementation(async patch =>
      ({ ...app.info!, settings: { ...app.info!.settings, ...patch } }))
    const days = (count: number) => ({ streak: 2, days: [{ date: '2026-03-29', count }] })
    vi.spyOn(api, 'studyDays').mockResolvedValueOnce(days(2)).mockResolvedValueOnce(days(5))
    const view = render(DailyGoal, {
      global: {
        plugins: [pinia, createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: {
          UPopover: { template: '<div><slot/><slot name="content"/></div>' },
          UIcon: true,
          UButton: { template: '<button><slot/></button>' },
          CarrelSegmented: { template: `<button @click="$emit('update:modelValue', '5')">5</button>` },
        },
      },
    })
    await waitFor(() => expect(view.getByText('2/3')).toBeTruthy())
    await fireEvent.click(view.getByText('5'))
    expect(saved).toHaveBeenCalledWith({ daily_goal: 5 })
    expect(view.getByText('2/5')).toBeTruthy()
    useUiStore().studyRevision++
    await waitFor(() => expect(view.getByText('5/5')).toBeTruthy())
    expect(view.getByText('Goal reached')).toBeTruthy()
    view.unmount()
  })

  it('keeps sound opt-in, plays distinct bells and stops scheduling the score on mute', async () => {
    session()
    vi.useFakeTimers()
    const start = vi.fn()
    class Synth {
      currentTime = 0
      createOscillator() {
        return { frequency: { value: 0 }, start, stop: vi.fn(), connect: (node: unknown) => node }
      }
      createGain() {
        return { connect: vi.fn(), disconnect: vi.fn(), gain: {
          setValueAtTime: vi.fn(), linearRampToValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn(), setTargetAtTime: vi.fn(),
        } }
      }
    }
    vi.stubGlobal('AudioContext', Synth)
    const audio = await import('~/lib/rewards/audio')
    audio.cue('correct')
    expect(start).not.toHaveBeenCalled()
    app.info!.settings.study_sounds = true
    audio.cue('correct')
    expect(start).toHaveBeenCalledTimes(4)
    audio.startMusic()
    expect(audio.playing.value).toBe(true)
    audio.stopMusic()
    const played = start.mock.calls.length
    expect(played).toBeGreaterThan(4)
    vi.advanceTimersByTime(5000)
    expect(start).toHaveBeenCalledTimes(played)
    expect(audio.playing.value).toBe(false)
  })
})
