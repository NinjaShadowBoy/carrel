import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const registry = new Map<string, bigint>()
let all = 0n
for (const row of readFileSync(fileURLToPath(new URL('../../slices.txt', import.meta.url)), 'utf8').trim().split(/\r?\n/)) {
  const match = /^(\d+) ([a-z][a-z0-9_]*)$/.exec(row)
  if (!match || Number(match[1]) >= 64) throw new Error('Invalid slice: ' + row)
  const bit = 1n << BigInt(match[1]!)
  if (all & bit || registry.has(match[2]!)) throw new Error('Duplicate slice: ' + row)
  registry.set(match[2]!, bit)
  all |= bit
}

export function selection(value = 'all') {
  const input = value.trim().toLowerCase()
  let mask = 0n
  if (input === 'all') mask = all
  else if (/^0x[0-9a-f]+$/.test(input)) mask = BigInt(input)
  else if (input !== 'none') {
    for (const key of input.split(',')) {
      const bit = registry.get(key.trim())
      if (!bit) throw new Error('Unknown slice: ' + key)
      mask |= bit
    }
  }
  if (mask & ~all) throw new Error('Mask contains unallocated bits')
  const names = [...registry].filter(([, bit]) => mask & bit).map(([name]) => name)
  return { names, hex: '0x' + mask.toString(16).padStart(4, '0') }
}

export function stripSlices(text: string, names: string[], file: string) {
  if (!text.includes('#slice ') && !text.includes('#end ')) return text
  const stack: string[] = []
  const result = text.split('\n').map((line, i) => {
    const m = /^\s*(?:\/\/|<!--|\/\*)\s*#(slice|end) (\w+)\s*(?:-->|\*\/)?\s*$/.exec(line)
    if (!m) return stack.every(key => names.includes(key)) ? line : ''
    const key = m[2]!
    if (!registry.has(key) || (m[1] === 'end' && stack.pop() !== key)) throw new Error(file + ':' + (i + 1) + ': invalid slice ' + key)
    if (m[1] === 'slice') stack.push(key)
    return ''
  })
  if (stack.length) throw new Error(file + ': unclosed slice ' + stack.pop())
  return result.join('\n')
}

// Skip entire modules before Nuxt scans pages, components and composables.
// Paths are relative to app/. Keep data readers shared between builds.
const owners: Record<string, string[]> = {
  assistant: ['components/AssistantPanel.vue', 'components/assistant', 'stores/chat.ts', 'lib/chatHistory.ts', 'lib/proactiveContext.ts'],
  analytics: ['pages/analytics.vue', 'components/analytics'],
  packages: ['components/PackageImportDialog.vue', 'i18n/packages.en.ts', 'i18n/packages.fr.ts'],
  changelog: ['components/WhatsNew.vue', 'stores/whatsnew.ts'],
  rewards: ['components/rewards', 'components/ui/ButlerFigure.vue', 'lib/rewards'],
  quotas: ['i18n/quotas.en.ts', 'i18n/quotas.fr.ts'],
  rounds: ['components/lesson/PracticeRound.vue'],
  anatomy: ['components/lesson/AnatomyFigure.vue', 'components/lesson/AnatomyStacks.vue',
    'lib/anatomy/iso.ts', 'lib/anatomy/solid.ts', 'lib/anatomy/mixer.ts', 'lib/anatomy/stacks.ts'],
}

export function includeSource(path: string, names: string[]) {
  return Object.entries(owners).every(([name, paths]) =>
    names.includes(name) || !paths.some(prefix => path === prefix || path.startsWith(prefix + '/')))
}
