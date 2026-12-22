<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { paintButler, type Mood, type Pose } from '~/lib/rewards/butler'
import { cue } from '~/lib/rewards/audio'

const props = withDefaults(defineProps<{ mood?: Mood; size?: number }>(), { mood: 'ready', size: 88 })
const canvas = ref<HTMLCanvasElement>()
const pose: Pose = { look: 0, pitch: 0, raise: 0, leftRaise: 0, ponder: 0, tilt: 0, grin: 0 }
let frame = 0, start = 0, last = 0, look = 0, pitch = 0
let visible = true
let motion: MediaQueryList | undefined
let observer: IntersectionObserver | undefined
let context: CanvasRenderingContext2D | null = null
let reaction: Mood | undefined

function draw(now: number) {
  frame = 0
  if (!context || !visible || document.hidden) return
  const still = !!motion?.matches
  let t = (now - start) / 1000
  if (reaction && t > 1.5 && !still) {
    reaction = undefined
    start = now
    t = 0
  }
  const mood = reaction ?? props.mood
  const happy = mood === 'success' || mood === 'complete'
  const thinking = mood === 'thinking'
  const follow = still || !last ? 1 : 1 - Math.exp(-(now - last) / 85)
  last = now
  const ease = (v: number, target: number) => v + (target - v) * follow
  pose.look = ease(pose.look, (!still && look) || (thinking ? .65 : 0))
  pose.pitch = ease(pose.pitch, (!still && pitch) || (thinking ? -.4 : 0))
  pose.raise = ease(pose.raise, +happy)
  pose.leftRaise = ease(pose.leftRaise, +(mood === 'complete'))
  pose.ponder = ease(pose.ponder, +thinking)
  pose.tilt = ease(pose.tilt, mood === 'retry' ? -.13 : thinking ? .085 : 0)
  pose.grin = ease(pose.grin, +happy)
  context.clearRect(0, 0, 160, 160)
  paintButler(context, pose, mood, t, still)
  if (!still) frame = requestAnimationFrame(draw)
}

function resume() {
  cancelAnimationFrame(frame)
  draw(performance.now())
}
function react(next?: Mood) {
  reaction = next
  start = performance.now()
  resume()
}
function greet() {
  react(reaction ? undefined : 'complete')
  cue('hello')
}
function followPointer(event: PointerEvent) {
  const rect = canvas.value?.getBoundingClientRect()
  if (!rect?.width || motion?.matches) return
  look = 2 * (event.clientX - rect.left) / rect.width - 1
  pitch = 2 * (event.clientY - rect.top) / rect.height - 1
}

watch(() => props.mood, () => react())
onMounted(() => {
  if (!canvas.value || typeof CanvasRenderingContext2D === 'undefined') return
  context = canvas.value.getContext('2d')
  if (!context) return
  context.scale(2.5, 2.5)
  motion = matchMedia('(prefers-reduced-motion: reduce)')
  motion.addEventListener('change', resume)
  document.addEventListener('visibilitychange', resume)
  observer = new IntersectionObserver(([entry]) => {
    visible = !!entry?.isIntersecting
    resume()
  })
  observer.observe(canvas.value)
  react()
})
onBeforeUnmount(() => {
  motion?.removeEventListener('change', resume)
  document.removeEventListener('visibilitychange', resume)
  observer?.disconnect()
  cancelAnimationFrame(frame)
})
</script>

<template>
  <button type="button" class="butler" :style="{ '--size': size + 'px' }" :data-mood="mood"
    :aria-label="$t('rewards.greet')" @click="greet" @pointermove="followPointer" @pointerleave="look = pitch = 0">
    <canvas ref="canvas" width="400" height="400" aria-hidden="true" />
  </button>
</template>

<style scoped>
.butler {
  display: block; flex: none; width: var(--size); aspect-ratio: 1;
  background: none; border: 0; padding: 0; border-radius: 25%; cursor: pointer;
}
.butler:focus-visible { outline: 2px solid var(--primary); outline-offset: 3px; }
canvas { display: block; width: 100%; pointer-events: none; }
</style>
