import { describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { render } from '@testing-library/vue'
import type { AppInfo, JobType } from '~/api/types'
import ButlerSpot from '~/components/ButlerSpot.vue'
import en from '~/i18n/en'
import { actForJob, actForTool, type ButlerAct } from '~/lib/butlerActs'
import { ACTS } from '~/lib/rewards/butler/acts'
import { VIEWS } from '~/lib/rewards/butler/figure'
import { HEAD_Y } from '~/lib/rewards/butler/head'
import { Manners } from '~/lib/rewards/butler/manners'
import { Rig, stillFrame } from '~/lib/rewards/butler/rig'
import { app } from '~/stores/app'

const acts = Object.keys(ACTS) as ButlerAct[]

function run(rig: Rig, seconds: number, each: () => void = () => {}) {
  for (let i = 0; i < seconds * 60; i++) {
    rig.advance(1 / 60)
    each()
  }
}

describe('Butler', () => {
  it('keeps both hands in view while changing from any act to any other', () => {
    const [left, top, span] = VIEWS.full
    for (const from of acts) for (const to of acts) {
      const rig = new Rig()
      rig.play(from)
      run(rig, .8)
      rig.play(to)
      run(rig, 1.2, () => {
        const { pose } = rig.frame()
        for (const [x, y] of [[pose.lx, pose.ly], [pose.rx, pose.ry]] as const) {
          expect(x, `${from} to ${to}`).toBeGreaterThan(left)
          expect(x, `${from} to ${to}`).toBeLessThan(left + span)
          expect(y, `${from} to ${to}`).toBeGreaterThan(top)
          expect(y, `${from} to ${to}`).toBeLessThan(0)
        }
      })
    }
  })

  it('keeps his ears in view, however high he jumps', () => {
    for (const act of acts) for (let take = 0; take < 3; take++) {
      const rig = new Rig()
      for (let i = 0; i <= take; i++) rig.play(act)
      run(rig, 5, () => {
        const { pose, lift } = rig.frame()
        const ears = (HEAD_Y - 58 + pose.headY) * (1 - pose.squash) - lift
        expect(ears, `${act}, take ${take}`).toBeGreaterThan(VIEWS.full[1])
      })
    }
  })

  it('does not celebrate or console the same way twice in a row', () => {
    for (const act of ['cheer', 'comfort'] as const) {
      const rig = new Rig()
      rig.play(act)
      run(rig, 1.8)
      const first = rig.frame()
      rig.play(act)
      run(rig, 1.8)
      expect(rig.frame().pose.ry, act).not.toBeCloseTo(first.pose.ry, 0)
    }
  })

  it('comes down when a jump is cut short', () => {
    const rig = new Rig()
    rig.play('cheer')
    run(rig, .35)
    const { lift } = rig.frame()
    expect(lift).toBeGreaterThan(5)
    rig.play('idle')
    run(rig, 1 / 60)
    expect(rig.frame().lift).toBeGreaterThan(lift - 4)
    run(rig, .5)
    expect(rig.frame().lift).toBe(0)
  })

  it('enjoys being stroked, but not a pointer passing by', () => {
    const manners = new Manners()
    for (let i = 0; i <= 10; i++) manners.stroke(i * 20, 100, i * 16)
    expect(manners.act).toBeNull()
    for (let i = 0; i < 40; i++) manners.stroke(50 + Math.sin(i / 3) * 30, 100, 200 + i * 16)
    expect(manners.act).toBe('pat')
    manners.settle(1, 1200)
    expect(manners.act).toBe('pat')
    manners.settle(3, 3000)
    expect(manners.act).toBeNull()
  })

  it('starts when he is poked in his sleep', () => {
    const manners = new Manners()
    expect(manners.poke(true)).toBe('wake')
    expect(manners.poke(false)).toBe('giggle')
  })

  it('puts one tool away before taking the next', () => {
    const rig = new Rig()
    rig.play('read')
    run(rig, 1)
    expect(rig.frame()).toMatchObject({ tool: 'book' })
    rig.play('grade')
    let grip = 1
    run(rig, 1.5, () => {
      const f = rig.frame()
      if (f.tool === 'book') grip = f.grip
    })
    expect(grip).toBeLessThan(.05)
    expect(rig.frame().tool).toBe('exam')
  })

  it('lets the small one rest between blinks, and only when idle', () => {
    const rig = new Rig()
    run(rig, 1)
    const rest = rig.rest()
    expect(rest).toBeGreaterThan(1)
    rig.skip(rest)
    run(rig, .1)
    expect(rig.frame().pose.lid).toBeGreaterThan(.5)
    rig.play('write')
    run(rig, 1)
    expect(rig.rest()).toBe(0)
  })

  it('holds a finished pose for people who prefer no motion', () => {
    for (const act of acts) {
      expect(stillFrame(act)).toEqual(stillFrame(act))
      expect(stillFrame(act)).toMatchObject({ still: true, lift: 0, breath: 0 })
    }
    expect(stillFrame('search')).toMatchObject({ tool: 'lens', grip: 1 })
  })

  it('has an act and a line for every job', () => {
    const jobs: JobType[] = ['course.plan', 'lesson.create', 'resources.find', 'materials.digest',
      'materials.classify', 'exam.grade', 'thread.answer', 'tools.d2']
    expect(jobs.map(actForJob)).toEqual(['plan', 'write', 'search', 'read', 'sort', 'grade', 'think', 'serve'])
    for (const job of jobs) expect(en.butler.work).toHaveProperty(actForJob(job))
    expect(['search_course', 'inspect_course', 'start_exam', 'set_file_role', 'navigate'].map(actForTool))
      .toEqual(['search', 'read', 'plan', 'sort', 'serve'])
  })

  it('gives its place to the fallback when he is turned off', () => {
    vi.stubGlobal('CanvasRenderingContext2D', undefined)
    setActivePinia(createPinia())
    const show = (show_butler: boolean) => {
      app.info = { settings: { show_butler } } as AppInfo
      const view = render(ButlerSpot, { props: { job: 'exam.grade' }, slots: { default: '<i>icon</i>' } })
      const seen = [!!view.container.querySelector('[data-act="grade"]'), !!view.queryByText('icon')]
      view.unmount()
      return seen
    }
    expect(show(true)).toEqual([true, false])
    expect(show(false)).toEqual([false, true])
    vi.unstubAllGlobals()
  })
})
