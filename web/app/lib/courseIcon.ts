// Course icons (Lucide subset) and sanitised inline SVG support.
// Stored in course.json as:
//   - ""              -> automatic from title
//   - "database"      -> Lucide icon (i-lucide-database)
//   - "svg:<svg...>"  -> custom monochrome SVG
// Lucide names here are written as "i-lucide-…" so nuxt.config.ts includes
// the core subject set in virtual:lucide-subset for instant boot rendering.
import DOMPurify from 'dompurify'
import { PALETTE } from './color'

interface SubjectIcon {
  icon: string // full Iconify name ("i-lucide-…")
  words: string[] // accent-free, lowercase stems matched in the title
}

// First match wins for Lucide subjects: specific subjects before generic ones.
export const SUBJECT_ICONS: SubjectIcon[] = [
  { icon: 'i-lucide-shield', words: ['securite', 'security', 'ssi', 'attaque', 'pentest', 'cyber'] },
  { icon: 'i-lucide-key-round', words: ['cryptograph', 'chiffr', 'crypto'] },
  { icon: 'i-lucide-database', words: ['donnee', 'data base', 'database', 'base de', 'sql', 'requete', 'query', 'gdge', 'sgbd'] },
  { icon: 'i-lucide-cloud', words: ['cloud', 'nuage', 'devops', 'sre', 'infrastructure'] },
  { icon: 'i-lucide-network', words: ['repart', 'distribu', 'reseau', 'network', 'protocol', 'tcp', 'http'] },
  { icon: 'i-lucide-flask-conical', words: ['test', 'mutation', 'verification', 'validation', 'qualite', 'qa'] },
  { icon: 'i-lucide-brain-circuit', words: ['intelligence artificielle', 'machine learning', 'apprentissage', 'neuron', 'deep learning', 'nlp', 'llm', 'ia ', 'ai '] },
  { icon: 'i-lucide-chart-line', words: ['statist', 'probabil', 'econometr', 'stochasti'] },
  { icon: 'i-lucide-chart-column', words: ['analyse de donnees', 'data science', 'visualis', 'analytics'] },
  { icon: 'i-lucide-box', words: ['3d', 'graphique', 'graphics', 'rendu', 'shader', 'raytrac'] },
  { icon: 'i-lucide-terminal', words: ['systeme d exploitation', 'operating system', 'unix', 'linux', 'shell', 'make', 'noyau', 'kernel'] },
  { icon: 'i-lucide-code-xml', words: ['programm', 'compil', 'langage', 'logiciel', 'software', 'genie', 'code', 'web', 'frontend', 'backend'] },
  { icon: 'i-lucide-git-fork', words: ['algorith', 'graphe', 'graph', 'complexit', 'structure de donnee'] },
  { icon: 'i-lucide-cpu', words: ['architecture des ordinateurs', 'electroni', 'processeur', 'hardware', 'embarque', 'embedded', 'fpga', 'asic', 'microcontroleur'] },
  { icon: 'i-lucide-circuit-board', words: ['circuit', 'numerique', 'vhdl', 'verilog', 'pcb', 'capteur'] },
  { icon: 'i-lucide-bot', words: ['robot', 'automat', 'asservissement', 'control'] },
  { icon: 'i-lucide-audio-waveform', words: ['signal', 'audio', 'fourier', 'acousti', 'telecomm'] },
  { icon: 'i-lucide-smartphone', words: ['mobile', 'android', 'ios', 'flutter'] },
  { icon: 'i-lucide-server', words: ['serveur', 'server', 'systeme', 'admin', 'cluster', 'conteneur', 'container'] },
  { icon: 'i-lucide-binary', words: ['binaire', 'assembleur', 'assembly', 'bas niveau', 'low level', 'codage', 'information'] },
  { icon: 'i-lucide-bug', words: ['debug', 'vuln', 'reverse', 'malware', 'forensic'] },
  { icon: 'i-lucide-gamepad-2', words: ['jeu', 'game', 'ludique', 'moteur'] },
  { icon: 'i-lucide-sigma', words: ['math', 'algebr', 'analyse', 'calcul', 'equation', 'topolog', 'geometr'] },
  { icon: 'i-lucide-pi', words: ['arithmeti', 'theorie des nombres', 'number theory', 'trigonometr'] },
  { icon: 'i-lucide-infinity', words: ['theorie', 'logique formelle', 'automate', 'calculabilit', 'lambda'] },
  { icon: 'i-lucide-atom', words: ['physi', 'quantique', 'quantum', 'mecanique', 'electromagnet', 'relativit', 'thermodynam'] },
  { icon: 'i-lucide-orbit', words: ['astronom', 'astrophys', 'espace', 'space', 'cosmolog', 'planete'] },
  { icon: 'i-lucide-flame', words: ['energie', 'thermique', 'combustion', 'chaleur'] },
  { icon: 'i-lucide-flask-round', words: ['chimi', 'chemis', 'organique', 'molecul', 'materiau'] },
  { icon: 'i-lucide-dna', words: ['biolog', 'genet', 'genom', 'bioinform', 'cellul', 'biochimi'] },
  { icon: 'i-lucide-brain', words: ['neuroscien', 'cogniti', 'memoire', 'cerveau'] },
  { icon: 'i-lucide-stethoscope', words: ['medecin', 'medic', 'sante', 'health', 'anatom', 'clinique', 'pharmac'] },
  { icon: 'i-lucide-heart-pulse', words: ['cardiolog', 'physiolog', 'sport', 'nutrition'] },
  { icon: 'i-lucide-scale', words: ['droit', 'law', 'juridi', 'legal', 'contrat', 'contract', 'constitution'] },
  { icon: 'i-lucide-landmark', words: ['histoire', 'history', 'politi', 'institution', 'antiquit', 'civilisation'] },
  { icon: 'i-lucide-trending-up', words: ['econom', 'financ', 'marche', 'market', 'comptab', 'account', 'bourse', 'macro', 'microeconom'] },
  { icon: 'i-lucide-briefcase', words: ['gestion', 'management', 'entreprise', 'business', 'projet', 'project', 'strateg', 'marketing'] },
  { icon: 'i-lucide-globe', words: ['geograph', 'international', 'monde', 'world', 'geopolit'] },
  { icon: 'i-lucide-compass', words: ['navigation', 'exploration', 'orientation', 'urbanisme'] },
  { icon: 'i-lucide-languages', words: ['anglais', 'english', 'francais', 'espagnol', 'allemand', 'japonais', 'chinois', 'langue', 'linguist', 'traduction'] },
  { icon: 'i-lucide-book-open', words: ['litter', 'literat', 'lecture', 'roman', 'poesie', 'ecriture'] },
  { icon: 'i-lucide-feather', words: ['redaction', 'essai', 'journalism', 'editorial', 'calligraph'] },
  { icon: 'i-lucide-lightbulb', words: ['philosoph', 'ethique', 'ethic', 'logique', 'logic', 'epistemolog'] },
  { icon: 'i-lucide-palette', words: ['art', 'peinture', 'paint', 'dessin', 'drawing', 'couleur'] },
  { icon: 'i-lucide-pen-tool', words: ['design', 'typograph', 'ux', 'ui', 'ergonom', 'ihm'] },
  { icon: 'i-lucide-music', words: ['musique', 'music', 'harmon', 'solfege', 'piano', 'guitare'] },
  { icon: 'i-lucide-camera', words: ['photo', 'cinema', 'film', 'video', 'montage'] },
  { icon: 'i-lucide-building-2', words: ['architectur', 'urban', 'construction', 'genie civil', 'batiment'] },
  { icon: 'i-lucide-message-square', words: ['communication', 'rhetori', 'oral', 'debat', 'presentation'] },
  { icon: 'i-lucide-users', words: ['sociolog', 'psycholog', 'human', 'anthropolog', 'pedagog'] },
  { icon: 'i-lucide-leaf', words: ['ecolog', 'environ', 'climat', 'agri', 'botani', 'durable'] },
  { icon: 'i-lucide-mountain', words: ['geolog', 'terre', 'mineral', 'volcan', 'glaciolog'] },
  { icon: 'i-lucide-calculator', words: ['numeri', 'numeric', 'optimis', 'lineaire', 'matrice'] },
  { icon: 'i-lucide-rocket', words: ['aerospat', 'avion', 'propulsion', 'startup', 'innovation'] },
  { icon: 'i-lucide-cog', words: ['mecanique', 'industriel', 'production', 'fabrication', 'cao'] },
]

/** Curated Lucide subject icons offered in course forms, in a stable order. */
export const ICON_CHOICES = [
  ...new Set(SUBJECT_ICONS.map((s) => s.icon)),
  'i-lucide-graduation-cap',
  'i-lucide-layers',
  'i-lucide-microscope',
  'i-lucide-zap',
  'i-lucide-wrench',
  'i-lucide-map',
  'i-lucide-sparkles',
  'i-lucide-library',
  'i-lucide-bookmark',
  'i-lucide-award',
  'i-lucide-target',
  'i-lucide-puzzle',
  'i-lucide-telescope',
  'i-lucide-magnet',
  'i-lucide-waves',
  'i-lucide-hourglass',
].map((i) => i.slice('i-lucide-'.length))

const FALLBACK = 'graduation-cap'

/** Lowercase text without accents. */
export function plainText(s: string): string {
  return s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase()
}

// Accent-free lowercase words separated by single spaces, padded.
function fold(s: string): string {
  return ` ${plainText(s).replace(/[^a-z0-9+#]+/g, ' ')} `
}

/** How many of a subject's words the folded text contains. */
function hits(words: string[], folded: string): number {
  return words.filter((w) => folded.includes(` ${w}`)).length
}

export function isCustomSvgIcon(spec: string | undefined): boolean {
  return !!spec && spec.startsWith('svg:')
}

export type ParsedCourseIcon =
  | { kind: 'lucide'; name: string }
  | { kind: 'svg'; svg: string }

/** Parse a stored course icon string (or fallback suggestion) into its kind. */
export function parseCourseIcon(spec: string): ParsedCourseIcon {
  if (spec.startsWith('svg:')) return { kind: 'svg', svg: spec.slice(4) }
  if (spec.startsWith('si:')) return { kind: 'lucide', name: FALLBACK }
  return { kind: 'lucide', name: spec || FALLBACK }
}

/** Sanitise an inline SVG string for safe rendering inside CourseIcon. */
export function sanitizeCourseSvg(svg: string): string {
  return DOMPurify.sanitize(svg, {
    USE_PROFILES: { svg: true, svgFilters: false },
    FORBID_TAGS: ['script', 'foreignObject', 'image', 'iframe', 'object', 'embed', 'use', 'style'],
    FORBID_ATTR: ['onload', 'onerror', 'onclick', 'onmouseover', 'href', 'xlink:href'],
  })
}

/** The Lucide subject icon for a title when the course has none. */
export function suggestIcon(title: string, short = ''): string {
  const t = fold(`${title} ${short}`)
  for (const s of SUBJECT_ICONS) {
    if (hits(s.words, t) > 0) return s.icon.slice('i-lucide-'.length)
  }
  return FALLBACK
}

/** Resolved icon spec for a course (stored value or title suggestion). */
export function resolvedCourseIcon(c: { icon?: string; title: string; short?: string }): string {
  if (!c.icon || c.icon.startsWith('si:')) return suggestIcon(c.title, c.short)
  return c.icon
}

/** Full Iconify name of a course's icon. */
export function courseIcon(c: { icon?: string; title: string; short?: string }): string {
  const parsed = parseCourseIcon(resolvedCourseIcon(c))
  if (parsed.kind === 'lucide') return `i-lucide-${parsed.name}`
  return `i-lucide-${FALLBACK}`
}

/** The first palette colour no other course uses (the least used one when all are taken). */
export function pickColor(used: string[]): string {
  const n = new Map(PALETTE.map((p) => [p.toLowerCase(), 0]))
  for (const u of used) {
    const k = u.toLowerCase()
    if (n.has(k)) n.set(k, n.get(k)! + 1)
  }
  let best = PALETTE[0]
  let min = Infinity
  for (const p of PALETTE) {
    const c = n.get(p.toLowerCase())!
    if (c < min) {
      min = c
      best = p
    }
  }
  return best
}
