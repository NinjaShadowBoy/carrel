import { ref } from 'vue'
import { app } from '~/stores/app'

export const playing = ref(false)
export const volume = ref(35)
export const supported = typeof AudioContext !== 'undefined'
let audio: AudioContext | undefined
let bus: GainNode | undefined
let timer: ReturnType<typeof setTimeout> | undefined

function unlock() {
  if (!supported) return
  try {
    audio ??= new AudioContext()
    if (audio.state === 'suspended') void audio.resume().catch(stopMusic)
    return audio
  } catch {
    // A disabled audio device must never interrupt an answer or save.
    return undefined
  }
}

// A quiet struck bell with a short, slightly inharmonic overtone.
function note(ctx: AudioContext, target: AudioNode, key: number, when: number, length: number, level: number) {
  const hz = 440 * 2 ** ((key - 69) / 12)
  for (const partial of [1, 2.01]) {
    const wave = ctx.createOscillator()
    const envelope = ctx.createGain()
    const end = when + length / partial
    wave.frequency.value = hz * partial
    envelope.gain.setValueAtTime(0, when)
    envelope.gain.linearRampToValueAtTime(level / partial ** 3, when + .013)
    envelope.gain.exponentialRampToValueAtTime(.00001, end)
    wave.connect(envelope).connect(target)
    wave.start(when)
    wave.stop(end)
  }
}

const motifs = { hello: [74, 81], correct: [69, 76], retry: [62, 59], complete: [62, 69, 73, 78] }
export function cue(event: keyof typeof motifs) {
  if (app.info?.settings.study_sounds !== true || document.hidden) return
  const ctx = unlock()
  if (!ctx) return
  motifs[event].forEach((key, index) => {
    note(ctx, ctx.destination, key, ctx.currentTime + .094 * index, .77, event === 'retry' ? .06 : .085)
  })
}

// Original eight-bar miniature in D, with a second, sparser variation.
// Schedule against the audio clock so rendering and typing cannot shift notes.
const bars = [
  [43, 59, 62, 69, 74, 71], [42, 57, 61, 69, 76, 74],
  [40, 55, 62, 66, 71, 69], [45, 59, 62, 64, 69, 0],
  [38, 57, 61, 66, 69, 76], [47, 57, 62, 66, 74, 71],
  [43, 59, 62, 69, 66, 64], [45, 57, 61, 64, 62, 0],
]

export function setVolume(value: number) {
  volume.value = value
  if (bus && audio) bus.gain.setTargetAtTime(value / 100, audio.currentTime, .02)
}

export function stopMusic() {
  clearTimeout(timer)
  const previous = bus
  bus = undefined
  playing.value = false
  if (previous && audio) {
    previous.gain.setTargetAtTime(0, audio.currentTime, .025)
    setTimeout(() => previous.disconnect(), 200)
  }
}

export function startMusic() {
  const ctx = unlock()
  if (!ctx || playing.value) return
  playing.value = true
  const track = ctx.createGain()
  track.connect(ctx.destination)
  bus = track
  setVolume(volume.value)
  let bar = 0, at = ctx.currentTime + .04
  function schedule() {
    if (!ctx || bus !== track) return
    const keys = bars[bar % bars.length]!
    at = Math.max(at, ctx.currentTime)
    keys.forEach((key, n) => {
      if (!key || (bar % 16 >= 8 && n === 4)) return
      note(ctx, track, key, at + [0, .38, .77, 1.15, 1.92, 2.3][n]!, n < 4 ? 4.7 : 3.2, n < 4 ? .092 : .053)
    })
    bar++
    at += 3.08
    timer = setTimeout(schedule, (at - ctx.currentTime - .5) * 1000)
  }
  schedule()
}
