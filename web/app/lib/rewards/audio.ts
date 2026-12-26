import { ref } from 'vue'
import { app } from '~/stores/app'
import { store } from '~/lib/storage'
import hello from './audio/hello.mp3'
import correct from './audio/correct.mp3'
import retry from './audio/retry.mp3'
import complete from './audio/complete.mp3'
import piano from './audio/piano.mp3'
import ambient from './audio/ambient.mp3'
import white from './audio/white.mp3'
import pink from './audio/pink.mp3'
import brown from './audio/brown.mp3'

const cues = { hello, correct, retry, complete }
const recordings = { piano, ambient, white, pink, brown }
type Track = keyof typeof recordings
export const tracks = Object.keys(recordings) as Track[]
const saved = store.get<Track>('carrel.track')
export const track = ref<Track>(saved && tracks.includes(saved) ? saved : 'piano')
export const playing = ref(false)
export const failed = ref(false)
export const volume = ref(35)
export const supported = typeof AudioContext !== 'undefined'
let audio: AudioContext | undefined
let current: AudioBufferSourceNode | undefined
let bus: GainNode | undefined
let generation = 0

async function load(url: string) {
  const ctx = audio ??= new AudioContext()
  if (ctx.state === 'suspended') await ctx.resume()
  const response = await fetch(url)
  if (!response.ok) throw new Error('Audio unavailable')
  const buffer = await ctx.decodeAudioData(await response.arrayBuffer())
  const source = ctx.createBufferSource()
  source.buffer = buffer
  return { ctx, source }
}

export async function cue(event: keyof typeof cues) {
  if (!supported || app.info?.settings.study_sounds !== true || document.hidden) return
  try {
    const { ctx, source } = await load(cues[event])
    if (!app.info.settings.study_sounds || document.hidden) return
    const level = ctx.createGain()
    level.gain.value = .32
    source.connect(level).connect(ctx.destination)
    source.start()
  } catch {
    // An unavailable audio device must never interrupt an answer.
  }
}

export function setVolume(value: number) {
  volume.value = value
  if (bus && audio) bus.gain.setTargetAtTime(value / 100, audio.currentTime, .02)
}

export function stopMusic() {
  generation++
  playing.value = false
  if (current && audio && bus) {
    bus.gain.setTargetAtTime(0, audio.currentTime, .025)
    current.stop(audio.currentTime + .15)
  }
  current = undefined
  bus = undefined
}

export async function startMusic() {
  if (!supported || playing.value) return
  const token = ++generation
  playing.value = true
  failed.value = false
  try {
    const { ctx, source } = await load(recordings[track.value])
    if (token !== generation) return
    current = source
    source.loop = true
    bus = ctx.createGain()
    bus.gain.value = 0
    source.connect(bus).connect(ctx.destination)
    setVolume(volume.value)
    source.start()
  } catch {
    if (token !== generation) return
    playing.value = false
    failed.value = true
  }
}

export function selectTrack(next: Track) {
  const resume = playing.value
  stopMusic()
  track.value = next
  store.set('carrel.track', next)
  if (resume) void startMusic()
}
