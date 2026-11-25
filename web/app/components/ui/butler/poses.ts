// The butler's poses: how long one loop lasts and when the jelly body gets a
// push (a "beat"), so squash and stretch land on the same frame as the CSS
// keyframes in ButlerFigure.vue. `at` is a fraction of the loop.
import type { Job, JobType } from '../../../api/types'
import type { Vec } from '../../../lib/mascotJelly'

export type Pose =
  | 'tea'
  | 'look'
  | 'search'
  | 'scramble'
  | 'think'
  | 'write'
  | 'grade'
  | 'sort'
  | 'translate'
  | 'serve'
  | 'read'
  | 'wait'
  | 'perch'
  | 'bow'
  | 'oops'
  | 'fly'

export interface Beat {
  at: number
  v: Vec
}
export interface PoseSpec {
  /** One loop, in ms. Mirrored into CSS as --period. */
  period: number
  /** Plays once (a reaction), instead of looping. */
  once?: boolean
  beats: Beat[]
}

export const POSES: Record<Pose, PoseSpec> = {
  tea: {
    period: 11000,
    beats: [
      { at: 0.36, v: { x: 0, y: 16 } },
      { at: 0.44, v: { x: 0, y: -22 } },
      { at: 0.68, v: { x: 0, y: 24 } },
      { at: 0.72, v: { x: 0, y: -30 } },
    ],
  },
  look: {
    period: 8000,
    beats: [
      { at: 0.11, v: { x: -14, y: 0 } },
      { at: 0.31, v: { x: 16, y: 0 } },
      { at: 0.53, v: { x: 0, y: -10 } },
      { at: 0.69, v: { x: 6, y: 6 } },
    ],
  },
  search: {
    period: 5200,
    beats: [
      { at: 0.7, v: { x: 0, y: -55 } },
      { at: 0.73, v: { x: -10, y: 0 } },
    ],
  },
  scramble: {
    period: 2000,
    beats: [
      { at: 0.12, v: { x: -18, y: -14 } },
      { at: 0.36, v: { x: 6, y: 18 } },
      { at: 0.62, v: { x: 18, y: -14 } },
      { at: 0.86, v: { x: -6, y: 18 } },
    ],
  },
  think: {
    period: 5600,
    beats: [
      { at: 0.7, v: { x: 0, y: -60 } },
      { at: 0.75, v: { x: 0, y: 18 } },
    ],
  },
  write: {
    period: 3600,
    beats: [
      { at: 0.7, v: { x: 0, y: 14 } },
      { at: 0.76, v: { x: 0, y: -20 } },
    ],
  },
  grade: {
    period: 4400,
    beats: [
      { at: 0.18, v: { x: 0, y: 9 } },
      { at: 0.34, v: { x: 0, y: 9 } },
      { at: 0.52, v: { x: 0, y: -12 } },
      { at: 0.6, v: { x: 4, y: 12 } },
    ],
  },
  sort: {
    period: 3200,
    beats: [
      { at: 0.42, v: { x: 12, y: -10 } },
      { at: 0.5, v: { x: 0, y: 10 } },
      { at: 0.92, v: { x: -12, y: -10 } },
      { at: 0.0, v: { x: 0, y: 10 } },
    ],
  },
  translate: {
    period: 4800,
    beats: [
      { at: 0.46, v: { x: -12, y: -8 } },
      { at: 0.96, v: { x: -12, y: -8 } },
    ],
  },
  serve: {
    period: 5000,
    beats: [
      { at: 0.4, v: { x: 0, y: -35 } },
      { at: 0.74, v: { x: 0, y: 16 } },
    ],
  },
  read: {
    period: 5600,
    beats: [
      { at: 0.4, v: { x: 0, y: -10 } },
      { at: 0.8, v: { x: -12, y: -8 } },
    ],
  },
  wait: {
    period: 4200,
    beats: [
      { at: 0.56, v: { x: 7, y: 0 } },
      { at: 0.58, v: { x: -7, y: 0 } },
      { at: 0.6, v: { x: 7, y: 0 } },
    ],
  },
  perch: {
    period: 6000,
    beats: [{ at: 0.84, v: { x: 0, y: 12 } }],
  },
  bow: {
    period: 1800,
    once: true,
    beats: [
      { at: 0.16, v: { x: 0, y: 40 } },
      { at: 0.8, v: { x: 0, y: -40 } },
    ],
  },
  oops: {
    period: 2200,
    once: true,
    beats: [
      { at: 0.12, v: { x: 0, y: -30 } },
      { at: 0.3, v: { x: 6, y: 0 } },
      { at: 0.4, v: { x: -6, y: 0 } },
    ],
  },
  /** Mid-air, while the mascot hops to the lesson bar and back. */
  fly: { period: 360, beats: [] },
}

/** What the butler does for each kind of AI task. */
const FOR_JOB: Record<JobType, Pose> = {
  'course.plan': 'think',
  'lesson.create': 'write',
  'lesson.translate': 'translate',
  'thread.answer': 'serve',
  'bank.build': 'scramble',
  'bank.extend': 'scramble',
  'exam.grade': 'grade',
  'reference.create': 'write',
  'resources.find': 'search',
  'materials.digest': 'read',
  'materials.classify': 'sort',
  'diagram.redraw': 'write',
  'tools.plantuml': 'think',
  'tools.d2': 'think',
  'tools.pdf': 'think',
}

export function jobPose(j: Pick<Job, 'type' | 'status'>): Pose {
  if (j.status === 'queued') return 'wait'
  return FOR_JOB[j.type] ?? 'think'
}

/** A stable offset into the loop, so rows doing the same task are not in step. */
export function loopOffset(id: string, pose: Pose): number {
  let h = 0
  for (let i = 0; i < id.length; i++) h = (h * 31 + id.charCodeAt(i)) | 0
  return -(Math.abs(h) % POSES[pose].period)
}
