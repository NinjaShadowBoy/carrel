/** An `anatomy` lesson block: data only, never SVG, styles or code. */
export const KINDS = ['stack', 'queue', 'tank', 'disk', 'server', 'chip', 'block'] as const
export const STATES = ['focus', 'ok', 'warn', 'danger', 'off'] as const
export type Kind = (typeof KINDS)[number]
export type State = (typeof STATES)[number]

export interface Part { id: string; label: string; kind: Kind; col: number; row: number; max: number }
export interface Link { id: string; from: string; to: string; label: string }
export interface Step {
  label: string
  detail: string
  /** Every known value at this step, including those set earlier. */
  values: Record<string, number>
  states: Record<string, State>
  flow: string[]
}
export interface AnatomyModel {
  title: string
  unit: string
  parts: Part[]
  links: Link[]
  steps: Step[]
  legend: Partial<Record<State, string>>
}

type Raw = Record<string, unknown>
const isObject = (v: unknown): v is Raw => !!v && typeof v === 'object' && !Array.isArray(v)
const text = (v: unknown, what: string) => {
  if (typeof v !== 'string' || !v.trim()) throw new Error(`anatomy: ${what} is missing`)
  return v
}
const list = (v: unknown, what: string, min: number, max: number) => {
  if (!Array.isArray(v) || v.length < min || v.length > max || !v.every(isObject)) {
    throw new Error(`anatomy: ${what} needs ${min} to ${max} entries`)
  }
  return v as Raw[]
}

/** Blocks written for the first version: numbered channels, one value each. */
function upgrade(raw: Raw): Raw {
  const channels = raw.channels
  if (!Array.isArray(channels) || raw.parts) return raw
  const kind = raw.view === 'stacks' ? 'stack' : 'tank'
  return {
    ...raw,
    parts: channels.map((label, i) => ({ id: `c${i}`, label, kind, at: [i, 0] })),
    steps: Array.isArray(raw.steps)
      ? raw.steps.map((step) => isObject(step) && Array.isArray(step.values)
        ? { ...step, values: Object.fromEntries(step.values.map((v, i) => [`c${i}`, v])) }
        : step)
      : raw.steps,
  }
}

/** Checks a block and fills in everything optional. Throws a readable error. */
export function readAnatomy(input: unknown): AnatomyModel {
  if (!isObject(input)) throw new Error('anatomy needs a JSON object')
  const raw = upgrade(input)
  const rawParts = list(raw.parts, 'parts', 2, 8)
  const rawSteps = list(raw.steps, 'steps', 2, 12)
  const columns = Math.min(4, rawParts.length)
  const parts = rawParts.map((p, i): Part => {
    const kind = p.kind as Kind
    if (!KINDS.includes(kind)) throw new Error(`anatomy: part kind must be ${KINDS.join(', ')}`)
    const at = Array.isArray(p.at) ? p.at : [i % columns, Math.floor(i / columns)]
    if (at.length !== 2 || !at.every(n => Number.isInteger(n) && n >= 0 && n <= 7)) throw new Error('anatomy: at must be [column, row], from 0 to 7')
    return { id: text(p.id, 'a part id'), label: text(p.label, 'a part label'), kind, col: at[0], row: at[1], max: Number(p.max) || 0 }
  })
  const ids = new Set(parts.map(p => p.id))
  if (ids.size !== parts.length) throw new Error('anatomy: two parts have the same id')
  if (new Set(parts.map(p => `${p.col},${p.row}`)).size !== parts.length) throw new Error('anatomy: two parts are at the same place')
  const links = (raw.links === undefined ? [] : list(raw.links, 'links', 0, 14)).map((l): Link => {
    const link = { id: text(l.id, 'a link id'), from: String(l.from), to: String(l.to), label: typeof l.label === 'string' ? l.label : '' }
    if (!ids.has(link.from) || !ids.has(link.to) || link.from === link.to) throw new Error(`anatomy: link ${link.id} must join two parts`)
    return link
  })
  let known: Record<string, number> = {}
  const steps = rawSteps.map((s): Step => {
    const values = isObject(s.values) ? s.values : {}
    const states = isObject(s.states) ? s.states : {}
    const flow = Array.isArray(s.flow) ? s.flow.map(String) : []
    for (const [id, value] of Object.entries(values)) {
      const part = parts.find(p => p.id === id)
      if (!part) throw new Error(`anatomy: values names an unknown part ${id}`)
      const counted = part.kind === 'stack' || part.kind === 'queue'
      if (typeof value !== 'number' || !Number.isFinite(value) || value < 0 || (counted && (!Number.isInteger(value) || value > 12))) {
        throw new Error(`anatomy: ${id} needs ${counted ? 'a whole number from 0 to 12' : 'a number from 0'}`)
      }
      known = { ...known, [id]: value }
    }
    for (const [id, state] of Object.entries(states)) {
      if (!ids.has(id) || !STATES.includes(state as State)) throw new Error(`anatomy: unknown state ${id}: ${String(state)}`)
    }
    const lost = flow.find(id => !links.some(l => l.id === id))
    if (lost !== undefined) throw new Error(`anatomy: flow names an unknown link ${lost}`)
    return { label: text(s.label, 'a step label'), detail: text(s.detail, 'a step detail'), values: known, states: states as Record<string, State>, flow }
  })
  for (const part of parts) {
    part.max = Math.max(part.max, ...steps.map(s => s.values[part.id] ?? 0)) || 1
  }
  const legend = isObject(raw.legend) ? raw.legend : {}
  return {
    title: text(raw.title, 'the title'),
    unit: typeof raw.unit === 'string' ? raw.unit : '',
    parts, links, steps,
    legend: Object.fromEntries(STATES.flatMap(s => typeof legend[s] === 'string' ? [[s, legend[s]]] : [])),
  }
}
