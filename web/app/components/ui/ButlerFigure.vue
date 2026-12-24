<script setup lang="ts">
// Runs Butler on a canvas: the rig moves him, the figure paints him. Use
// ButlerSpot to place him.
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import type { ButlerAct } from '~/lib/butlerActs'
import { cue } from '~/lib/rewards/audio'
import { paintButler } from '~/lib/rewards/butler/figure'
import { Rig, stillFrame } from '~/lib/rewards/butler/rig'

const props = defineProps<{ act: ButlerAct; bust?: boolean }>()

const DOZES_AFTER = 150_000 // ms without a sign of the learner
const TRICKS: ButlerAct[] = ['cheer', 'greet', 'serve']
const TRICK_LASTS = 3

const canvas = ref<HTMLCanvasElement>()
const rig = new Rig()
let context: CanvasRenderingContext2D | null = null
let motion: MediaQueryList | undefined
let onScreen: IntersectionObserver | undefined
let resized: ResizeObserver | undefined
let visible = true
let frame = 0
let nap: ReturnType<typeof setTimeout> | undefined
let last = 0
let seen = 0
let gaze: { x: number; y: number } | undefined
let trick: ButlerAct | null = null
let tricks = 0
let playing: ButlerAct | undefined

const calm = () => !!motion?.matches

function play(act: ButlerAct) {
  playing = act
  rig.play(act)
}

function choose(now: number) {
  if (trick && rig.elapsed > TRICK_LASTS) trick = null
  const dozes = !props.bust && props.act === 'idle' && now - seen > DOZES_AFTER
  const act = trick ?? (dozes ? 'sleep' : props.act)
  if (act !== playing) play(act)
}

function draw(now: number) {
  frame = 0
  const el = canvas.value
  if (!context || !el?.width || !visible || document.hidden) return
  const view = props.bust ? 'bust' : 'full'
  if (!calm()) {
    choose(now)
    rig.advance((now - last) / 1000, props.bust ? undefined : gaze)
    last = now
  }
  context.clearRect(0, 0, el.width, el.width)
  paintButler(context, el.width, view, calm() ? stillFrame(props.act) : rig.frame())
  if (calm()) return
  // The small one can stay on screen all day: wait for his next blink instead
  // of repainting a picture that does not change.
  const rest = props.bust ? rig.rest() : 0
  if (rest > .1) {
    nap = setTimeout(() => {
      rig.skip(rest)
      resume()
    }, rest * 1000)
  } else frame = requestAnimationFrame(draw)
}

function resume() {
  cancelAnimationFrame(frame)
  clearTimeout(nap)
  last = performance.now()
  draw(last)
}

function fit() {
  const el = canvas.value
  if (!el) return
  const pixels = Math.round(el.clientWidth * Math.min(3, devicePixelRatio || 1))
  // An untouched canvas is 300 by 150, so the width alone can match by chance.
  if (pixels && (pixels !== el.width || pixels !== el.height)) {
    el.width = el.height = pixels
    resume()
  }
}

function notice() {
  seen = performance.now()
}

function follow(event: PointerEvent) {
  notice()
  const box = canvas.value?.getBoundingClientRect()
  if (!box?.width) return
  // His eyes sit a third of the way down; far away counts little more than near.
  const x = event.clientX - box.left - box.width / 2, y = event.clientY - box.top - box.height / 3
  const reach = Math.hypot(x, y) + box.width
  gaze = { x: x / reach, y: y / reach }
}

function perform() {
  notice()
  trick = TRICKS[tricks++ % TRICKS.length]!
  play(trick)
  resume()
  void cue('hello')
}

watch(() => [props.act, props.bust], () => {
  trick = null
  if (context) resume()
})

onMounted(() => {
  if (!canvas.value || typeof CanvasRenderingContext2D === 'undefined') return
  context = canvas.value.getContext('2d')
  if (!context) return
  notice()
  motion = matchMedia('(prefers-reduced-motion: reduce)')
  motion.addEventListener('change', resume)
  document.addEventListener('visibilitychange', resume)
  if (!props.bust) {
    window.addEventListener('pointermove', follow, { passive: true })
    window.addEventListener('keydown', notice, { passive: true })
  }
  onScreen = new IntersectionObserver(([entry]) => {
    visible = !!entry?.isIntersecting
    if (visible) resume()
  })
  onScreen.observe(canvas.value)
  resized = new ResizeObserver(fit)
  resized.observe(canvas.value)
  fit()
})

onBeforeUnmount(() => {
  motion?.removeEventListener('change', resume)
  document.removeEventListener('visibilitychange', resume)
  window.removeEventListener('pointermove', follow)
  window.removeEventListener('keydown', notice)
  onScreen?.disconnect()
  resized?.disconnect()
  cancelAnimationFrame(frame)
  clearTimeout(nap)
  context = null
})
</script>

<template>
  <span v-if="bust" class="figure" aria-hidden="true"><canvas ref="canvas" /></span>
  <button v-else type="button" class="figure" :aria-label="$t('rewards.greet')" @click="perform">
    <canvas ref="canvas" aria-hidden="true" />
  </button>
</template>

<style scoped>
.figure { display: block; width: 100%; aspect-ratio: 1; padding: 0; border: 0; border-radius: 25%; background: none; }
button.figure { cursor: pointer; }
.figure:focus-visible { outline: 2px solid var(--primary); outline-offset: 3px; }
canvas { display: block; width: 100%; height: 100%; pointer-events: none; }
</style>
