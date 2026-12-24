import { afterEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { fireEvent, render, waitFor } from '@testing-library/vue'
import { createI18n } from 'vue-i18n'
import { api } from '~/api/client'
import type { AppInfo } from '~/api/types'
import { app } from '~/stores/app'
import { useUiStore } from '~/stores/ui'
import { jump } from '~/lib/rewards/butler/pose'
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
    expect(jump(.08).height).toBe(0)
    expect(jump(.08).squash).toBeGreaterThan(.08)
    expect(jump(.375).height).toBeCloseTo(14)
    expect(jump(.375).squash).toBeLessThan(0)
    expect(jump(.67).height).toBe(0)
    expect(jump(.67).squash).toBeGreaterThan(.08)
    expect(jump(2).height).toBe(0)
    expect(jump(2).squash).toBeCloseTo(0)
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

  it('keeps cues opt-in, plays recordings and cancels pending starts', async () => {
    session()
    const start = vi.fn()
    const stop = vi.fn()
    class Player {
      currentTime = 0
      decodeAudioData = vi.fn()
      createBufferSource() {
        return { start, stop, connect: (node: unknown) => node }
      }
      createGain() {
        return { connect: vi.fn(), gain: { value: 0, setTargetAtTime: vi.fn() } }
      }
    }
    vi.stubGlobal('AudioContext', Player)
    vi.stubGlobal('fetch', vi.fn(async () => new Response('audio')))
    const audio = await import('~/lib/rewards/audio')
    await audio.cue('correct')
    expect(start).not.toHaveBeenCalled()
    app.info!.settings.study_sounds = true
    await audio.cue('correct')
    expect(start).toHaveBeenCalledTimes(1)
    await audio.startMusic()
    expect(audio.playing.value).toBe(true)
    audio.selectTrack('brown')
    expect(stop).toHaveBeenCalledOnce()
    audio.stopMusic()
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(start).toHaveBeenCalledTimes(2)
    expect(audio.playing.value).toBe(false)
  })
})
