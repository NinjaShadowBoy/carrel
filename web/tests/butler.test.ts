import { describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { render } from '@testing-library/vue'
import type { AppInfo, JobType } from '~/api/types'
import ButlerSpot from '~/components/ButlerSpot.vue'
import en from '~/i18n/en'
import { actForJob, actForTool, type ButlerAct } from '~/lib/butlerActs'
import { ACTS, FILING, filing, slot } from '~/lib/rewards/butler/acts'
import { VIEWS } from '~/lib/rewards/butler/figure'
import { HEAD_Y, surface } from '~/lib/rewards/butler/head'
import { fineness, FINEST, onZoom } from '~/lib/rewards/butler/sharp'
import { Manners } from '~/lib/rewards/butler/manners'
import { distance, joint, point, rotate } from '~/lib/rewards/butler/space'
import { Rig, stillFrame } from '~/lib/rewards/butler/rig'
import { Trunk } from '~/lib/rewards/butler/trunk'
import { app } from '~/stores/app'

const acts = Object.keys(ACTS) as ButlerAct[]

function run(rig: Rig, seconds: number, each: () => void = () => {}) {
  for (let i = 0; i < seconds * 60; i++) {
    rig.advance(1 / 60)
    each()
  }
}

describe('Butler', () => {
  // One test per act: together they are too much for one time limit on a busy machine.
  it.each(acts)('keeps both hands in view while changing from %s to any other act', (from) => {
    const [left, top, span] = VIEWS.full
    for (const to of acts) {
      const rig = new Rig()
      rig.play(from)
      run(rig, .8)
      rig.play(to)
      const xs: number[] = [], ys: number[] = []
      run(rig, 1.2, () => {
        const { pose } = rig.frame()
        xs.push(pose.lx, pose.rx)
        ys.push(pose.ly, pose.ry)
      })
      expect(Math.min(...xs), `${from} to ${to}`).toBeGreaterThan(left)
      expect(Math.max(...xs), `${from} to ${to}`).toBeLessThan(left + span)
      expect(Math.min(...ys), `${from} to ${to}`).toBeGreaterThan(top)
      expect(Math.max(...ys), `${from} to ${to}`).toBeLessThan(0)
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

  it('turns in space without changing size', () => {
    const p = rotate(point(3, -4, 12), { yaw: .7, pitch: -.4, roll: .2 })
    expect(Math.hypot(p.x, p.y, p.z)).toBeCloseTo(13)
    // Bowing brings the crown toward the learner.
    expect(rotate(point(0, -10, 0), { yaw: 0, pitch: .8 }).z).toBeGreaterThan(5)
  })

  it('bends an elbow instead of shortening the arm, and stretches only out of reach', () => {
    const shoulder = point(0, 0), bend = point(1, 1, -1)
    const near = point(20, 20), far = point(90, 0)
    const elbow = joint(shoulder, near, 25, bend)
    expect(distance(shoulder, elbow)).toBeCloseTo(25)
    expect(distance(elbow, near)).toBeCloseTo(25)
    expect(distance(shoulder, joint(shoulder, far, 25, bend))).toBeLessThan(47)
  })

  it('keeps coat, legs and tail on one pair of hips in every move', () => {
    for (const act of acts) for (let take = 0; take < 3; take++) {
      const rig = new Rig()
      for (let i = 0; i <= take; i++) rig.play(act)
      let gap = 0
      run(rig, 4, () => {
        const body = new Trunk(rig.frame().pose, 0)
        gap = Math.max(gap, distance(body.place(0, -39, 0), body.hips(0, 0, 0)))
      })
      expect(gap, `${act}, take ${take}`).toBeLessThan(1)
    }
  })

  it('keeps the top of his head in place while he turns it', () => {
    for (let pitch = -.4; pitch <= .8; pitch += .1) {
      let last = surface({ yaw: -.7, pitch })(0, -57)
      for (let yaw = -.7; yaw <= .7; yaw += .05) {
        const top = surface({ yaw, pitch })(0, -57)
        expect(Math.abs(top.x), 'stripes stay under the tuft').toBeLessThan(16)
        expect(distance(top, last), 'nothing jumps').toBeLessThan(2.5)
        last = top
      }
    }
  })

  it('works on his own side of the page, then turns it round', () => {
    for (const act of ['write', 'read', 'grade', 'plan'] as const) {
      const rig = new Rig()
      rig.play(act)
      run(rig, 2)
      expect(rig.frame().pose.show, act).toBeLessThan(.05)
      let most = 0
      run(rig, 6, () => { most = Math.max(most, rig.frame().pose.show) })
      expect(most, act).toBeGreaterThan(.95)
      expect(stillFrame(act).pose.show, act).toBe(1)
    }
  })

  it('lets go of a sheet only once his hand is over its place in the box', () => {
    const rig = new Rig()
    rig.play('sort')
    let sheets = 0, before = 0
    run(rig, FILING.every * 4, () => {
      const { pose, t } = rig.frame(), { n, v } = filing(t)
      if (before < FILING.release && v >= FILING.release) {
        sheets++
        expect(Math.abs(pose.rx - slot(n)), `sheet ${n}`).toBeLessThan(2)
      }
      before = v
    })
    expect(sheets).toBe(4)
  })

  it('holds out the tea with both hands, side by side', () => {
    const rig = new Rig()
    rig.play('comfort')
    run(rig, 2.5)
    const { pose, tool } = rig.frame()
    expect(tool).toBe('tea')
    expect(pose.lx).toBeCloseTo(-pose.rx, 0)
    expect(pose.ly).toBeCloseTo(pose.ry, 0)
  })

  it('is drawn as finely as the screen shows him, zoomed in or not', () => {
    expect(fineness(200, 1, 1)).toBe(200)
    expect(fineness(200, 2, 1)).toBe(400)
    expect(fineness(200, 2, 3)).toBe(1200)
    for (const pinch of [1.1, 1.7, 2.2]) expect(fineness(200, 2, pinch)).toBeGreaterThanOrEqual(400 * pinch)
    expect(fineness(200, 2, .5), 'never coarser than the page').toBe(400)
    expect(fineness(2000, 3, 5)).toBe(FINEST)
  })

  it('hears of a zoom until he is told to stop listening', () => {
    const screens: EventTarget[] = []
    vi.stubGlobal('matchMedia', () => { screens.push(new EventTarget()); return screens.at(-1) })
    const changed = vi.fn()
    const stop = onZoom(changed)
    window.dispatchEvent(new Event('resize'))
    expect(changed).toHaveBeenCalledTimes(1)
    // Moved to another screen, twice.
    for (const calls of [2, 3]) {
      screens.at(-1)!.dispatchEvent(new Event('change'))
      expect(changed).toHaveBeenCalledTimes(calls)
    }
    stop()
    window.dispatchEvent(new Event('resize'))
    screens.at(-1)!.dispatchEvent(new Event('change'))
    expect(changed).toHaveBeenCalledTimes(3)
    vi.unstubAllGlobals()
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
