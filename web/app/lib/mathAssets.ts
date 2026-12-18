// Math rendering is loaded only when the source actually contains math.
// The render helpers stay synchronous: mathReady is a Vue ref, so a caller
// inside a computed/template re-renders with formatted math once loading ends.
import { ref } from 'vue'

type Engine = typeof import('./mathEngine')['engine']
type Plugin = typeof import('./mathEngine')['plugin']

export interface MathAssets {
  engine: Engine
  plugin: Plugin
}

export const mathReady = ref(false)

const MATH = /\$|\\\(|\\\[/
let loaded: MathAssets | null = null
let pending: Promise<MathAssets> | null = null

export function loadedEngine(): Engine | null {
  return loaded?.engine ?? null
}

export function loadedPlugin(): Plugin | null {
  return loaded?.plugin ?? null
}

/** True when source has math that is not ready yet. Reads the ref so Vue tracks it. */
export function needsMath(source: string): boolean {
  void mathReady.value
  return MATH.test(source) && !loaded
}

/** One shared JS + CSS load, no matter how many components ask for it. */
export function loadMath(): Promise<MathAssets> {
  if (pending) return pending
  pending = import('./mathEngine')
    .then(({ engine, plugin }) => {
      loaded = { engine, plugin }
      return loaded
    })
    .catch((err) => {
      pending = null
      throw err
    })
  return pending
}
