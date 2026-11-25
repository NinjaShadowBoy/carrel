// Course icons, real brand/tech logos, and custom generated SVGs.
// Stored in course.json as:
//   - ""              -> automatic from title
//   - "database"      -> Lucide icon (i-lucide-database)
//   - "si:python"     -> Simple Icons real logo (i-si-python, served as .i-si:python)
//   - "svg:<svg...>"  -> custom AI-generated 24x24 monochrome SVG
// Lucide names here are written as "i-lucide-…" so vite.config.ts includes
// the core subject set in virtual:lucide-subset for instant boot rendering.
import DOMPurify from 'dompurify'
import { PALETTE } from './color'

interface SubjectIcon {
  icon: string // full Iconify name ("i-lucide-…")
  words: string[] // accent-free, lowercase stems matched in the title
}

export interface LogoEntry {
  slug: string // Simple Icons slug (stored as "si:<slug>")
  title: string // human-readable display name
  words: string[] // accent-free lowercase match stems (title/short/search)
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

// Curated popular real logos (Simple Icons slugs) with friendly names and
// search/auto-suggestion keywords. All 3,580+ Simple Icons are searchable in
// the Logos tab of IconPicker; this list powers instant suggestions and the
// default curated view before typing a filter.
export const POPULAR_LOGOS: LogoEntry[] = [
  // Languages
  { slug: 'python', title: 'Python', words: ['python', 'py'] },
  { slug: 'rust', title: 'Rust', words: ['rust', 'cargo'] },
  { slug: 'c', title: 'C', words: ['langage c', 'c language', 'ansi c'] },
  { slug: 'cplusplus', title: 'C++', words: ['c++', 'cpp', 'cplusplus'] },
  { slug: 'csharp', title: 'C#', words: ['c#', 'csharp'] },
  { slug: 'openjdk', title: 'Java (OpenJDK)', words: ['java', 'jvm', 'openjdk', 'jdk'] },
  { slug: 'go', title: 'Go', words: ['golang', 'go language'] },
  { slug: 'typescript', title: 'TypeScript', words: ['typescript', 'ts'] },
  { slug: 'javascript', title: 'JavaScript', words: ['javascript', 'js', 'ecmascript'] },
  { slug: 'ocaml', title: 'OCaml', words: ['ocaml', 'caml'] },
  { slug: 'haskell', title: 'Haskell', words: ['haskell', 'ghc'] },
  { slug: 'elixir', title: 'Elixir', words: ['elixir', 'phoenix'] },
  { slug: 'erlang', title: 'Erlang', words: ['erlang', 'otp'] },
  { slug: 'scala', title: 'Scala', words: ['scala'] },
  { slug: 'kotlin', title: 'Kotlin', words: ['kotlin'] },
  { slug: 'swift', title: 'Swift', words: ['swift', 'swiftui'] },
  { slug: 'julia', title: 'Julia', words: ['julia'] },
  { slug: 'r', title: 'R', words: ['rstudio', 'langage r', 'r language'] },
  { slug: 'zig', title: 'Zig', words: ['zig'] },
  { slug: 'lua', title: 'Lua', words: ['lua'] },
  { slug: 'php', title: 'PHP', words: ['php'] },
  { slug: 'ruby', title: 'Ruby', words: ['ruby', 'rails'] },
  { slug: 'perl', title: 'Perl', words: ['perl'] },
  { slug: 'fortran', title: 'Fortran', words: ['fortran'] },
  { slug: 'dart', title: 'Dart', words: ['dart'] },
  { slug: 'clojure', title: 'Clojure', words: ['clojure'] },
  { slug: 'fsharp', title: 'F#', words: ['f#', 'fsharp'] },
  { slug: 'solidity', title: 'Solidity', words: ['solidity', 'ethereum', 'smart contract'] },
  { slug: 'webassembly', title: 'WebAssembly', words: ['webassembly', 'wasm'] },
  { slug: 'gnubash', title: 'Bash / Shell', words: ['bash', 'shell', 'sh'] },

  // Web & App Frameworks
  { slug: 'html5', title: 'HTML5', words: ['html', 'html5'] },
  { slug: 'css', title: 'CSS', words: ['css', 'css3'] },
  { slug: 'react', title: 'React', words: ['react', 'reactjs'] },
  { slug: 'vuedotjs', title: 'Vue.js', words: ['vue', 'vuejs', 'vuedotjs'] },
  { slug: 'angular', title: 'Angular', words: ['angular'] },
  { slug: 'svelte', title: 'Svelte', words: ['svelte', 'sveltekit'] },
  { slug: 'nextdotjs', title: 'Next.js', words: ['nextjs', 'next.js'] },
  { slug: 'nuxt', title: 'Nuxt', words: ['nuxt', 'nuxtjs'] },
  { slug: 'tailwindcss', title: 'Tailwind CSS', words: ['tailwind', 'tailwindcss'] },
  { slug: 'vite', title: 'Vite', words: ['vite'] },
  { slug: 'nodedotjs', title: 'Node.js', words: ['node', 'nodejs', 'node.js'] },
  { slug: 'bun', title: 'Bun', words: ['bun'] },
  { slug: 'deno', title: 'Deno', words: ['deno'] },
  { slug: 'django', title: 'Django', words: ['django'] },
  { slug: 'fastapi', title: 'FastAPI', words: ['fastapi'] },
  { slug: 'flask', title: 'Flask', words: ['flask'] },
  { slug: 'spring', title: 'Spring', words: ['spring', 'springboot'] },
  { slug: 'dotnet', title: '.NET', words: ['dotnet', '.net'] },
  { slug: 'flutter', title: 'Flutter', words: ['flutter'] },
  { slug: 'graphql', title: 'GraphQL', words: ['graphql'] },

  // Databases & Data
  { slug: 'postgresql', title: 'PostgreSQL', words: ['postgres', 'postgresql', 'psql'] },
  { slug: 'mysql', title: 'MySQL', words: ['mysql'] },
  { slug: 'sqlite', title: 'SQLite', words: ['sqlite'] },
  { slug: 'mongodb', title: 'MongoDB', words: ['mongo', 'mongodb', 'nosql'] },
  { slug: 'redis', title: 'Redis', words: ['redis'] },
  { slug: 'neo4j', title: 'Neo4j', words: ['neo4j', 'cypher'] },
  { slug: 'duckdb', title: 'DuckDB', words: ['duckdb'] },
  { slug: 'apachekafka', title: 'Apache Kafka', words: ['kafka'] },
  { slug: 'elasticsearch', title: 'Elasticsearch', words: ['elastic', 'elasticsearch'] },
  { slug: 'supabase', title: 'Supabase', words: ['supabase'] },
  { slug: 'firebase', title: 'Firebase', words: ['firebase'] },

  // Systems, Cloud & DevOps
  { slug: 'linux', title: 'Linux', words: ['linux', 'tux'] },
  { slug: 'ubuntu', title: 'Ubuntu', words: ['ubuntu'] },
  { slug: 'debian', title: 'Debian', words: ['debian'] },
  { slug: 'archlinux', title: 'Arch Linux', words: ['archlinux', 'arch linux'] },
  { slug: 'nixos', title: 'NixOS / Nix', words: ['nix', 'nixos'] },
  { slug: 'freebsd', title: 'FreeBSD', words: ['freebsd', 'bsd'] },
  { slug: 'apple', title: 'Apple / macOS', words: ['macos', 'apple', 'ios'] },
  { slug: 'android', title: 'Android', words: ['android'] },
  { slug: 'docker', title: 'Docker', words: ['docker', 'container'] },
  { slug: 'kubernetes', title: 'Kubernetes', words: ['kubernetes', 'k8s'] },
  { slug: 'terraform', title: 'Terraform', words: ['terraform'] },
  { slug: 'ansible', title: 'Ansible', words: ['ansible'] },
  { slug: 'nginx', title: 'Nginx', words: ['nginx'] },
  { slug: 'amazonwebservices', title: 'AWS', words: ['aws', 'amazon web services'] },
  { slug: 'googlecloud', title: 'Google Cloud', words: ['gcp', 'google cloud'] },
  { slug: 'cloudflare', title: 'Cloudflare', words: ['cloudflare'] },
  { slug: 'vercel', title: 'Vercel', words: ['vercel'] },
  { slug: 'git', title: 'Git', words: ['git'] },
  { slug: 'github', title: 'GitHub', words: ['github'] },
  { slug: 'gitlab', title: 'GitLab', words: ['gitlab'] },
  { slug: 'cmake', title: 'CMake', words: ['cmake'] },
  { slug: 'llvm', title: 'LLVM', words: ['llvm', 'clang'] },
  { slug: 'vim', title: 'Vim', words: ['vim'] },
  { slug: 'neovim', title: 'Neovim', words: ['neovim', 'nvim'] },

  // AI, ML & Scientific Computing
  { slug: 'pytorch', title: 'PyTorch', words: ['pytorch', 'torch'] },
  { slug: 'tensorflow', title: 'TensorFlow', words: ['tensorflow'] },
  { slug: 'keras', title: 'Keras', words: ['keras'] },
  { slug: 'scikitlearn', title: 'scikit-learn', words: ['scikit', 'sklearn', 'scikitlearn'] },
  { slug: 'pandas', title: 'Pandas', words: ['pandas'] },
  { slug: 'numpy', title: 'NumPy', words: ['numpy'] },
  { slug: 'scipy', title: 'SciPy', words: ['scipy'] },
  { slug: 'jupyter', title: 'Jupyter', words: ['jupyter', 'notebook'] },
  { slug: 'huggingface', title: 'Hugging Face', words: ['huggingface', 'transformers'] },
  { slug: 'openai', title: 'OpenAI', words: ['openai', 'gpt'] },
  { slug: 'anthropic', title: 'Anthropic', words: ['anthropic'] },
  { slug: 'claude', title: 'Claude', words: ['claude'] },
  { slug: 'nvidia', title: 'NVIDIA / CUDA', words: ['cuda', 'nvidia', 'gpu'] },
  { slug: 'opencv', title: 'OpenCV', words: ['opencv', 'computer vision', 'vision'] },
  { slug: 'wolfram', title: 'Wolfram / Mathematica', words: ['wolfram', 'mathematica'] },
  { slug: 'octave', title: 'GNU Octave', words: ['octave', 'matlab'] },

  // Graphics, 3D, Design & Hardware
  { slug: 'opengl', title: 'OpenGL', words: ['opengl', 'glsl'] },
  { slug: 'vulkan', title: 'Vulkan', words: ['vulkan'] },
  { slug: 'threedotjs', title: 'Three.js', words: ['threejs', 'three.js', 'webgl'] },
  { slug: 'blender', title: 'Blender', words: ['blender'] },
  { slug: 'unity', title: 'Unity', words: ['unity'] },
  { slug: 'unrealengine', title: 'Unreal Engine', words: ['unreal', 'unrealengine'] },
  { slug: 'godotengine', title: 'Godot', words: ['godot'] },
  { slug: 'figma', title: 'Figma', words: ['figma'] },
  { slug: 'arduino', title: 'Arduino', words: ['arduino'] },
  { slug: 'raspberrypi', title: 'Raspberry Pi', words: ['raspberry', 'raspberrypi'] },
  { slug: 'espressif', title: 'ESP32 / Espressif', words: ['esp32', 'espressif'] },
  { slug: 'kicad', title: 'KiCad', words: ['kicad'] },
  { slug: 'ros', title: 'ROS', words: ['ros', 'ros2'] },

  // Security & Networking
  { slug: 'wireshark', title: 'Wireshark', words: ['wireshark', 'pcap'] },
  { slug: 'kalilinux', title: 'Kali Linux', words: ['kali', 'kalilinux'] },
  { slug: 'owasp', title: 'OWASP', words: ['owasp'] },

  // Academic, Writing & Productivity
  { slug: 'latex', title: 'LaTeX', words: ['latex', 'tex'] },
  { slug: 'typst', title: 'Typst', words: ['typst'] },
  { slug: 'markdown', title: 'Markdown', words: ['markdown'] },
  { slug: 'obsidian', title: 'Obsidian', words: ['obsidian'] },
  { slug: 'notion', title: 'Notion', words: ['notion'] },
  { slug: 'anki', title: 'Anki', words: ['anki'] },
  { slug: 'zotero', title: 'Zotero', words: ['zotero'] },
  { slug: 'arxiv', title: 'arXiv', words: ['arxiv'] },
  { slug: 'ieee', title: 'IEEE', words: ['ieee'] },
  { slug: 'acm', title: 'ACM', words: ['acm'] },
  { slug: 'wikipedia', title: 'Wikipedia', words: ['wikipedia'] },
]

const logoBySlug = new Map<string, LogoEntry>(POPULAR_LOGOS.map((l) => [l.slug, l]))

/** Curated Lucide subject icons offered in the picker, in a stable order. */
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
// Keeps + and # for C++ / C# / F# matching.
function fold(s: string): string {
  return ` ${plainText(s).replace(/[^a-z0-9+#]+/g, ' ')} `
}

/** How many of a subject's words the folded text contains. */
function hits(words: string[], folded: string): number {
  return words.filter((w) => folded.includes(` ${w}`)).length
}

/** Exact-word match for logos (avoids matching "go" inside "algorithme" or "r" inside "reseau"). */
function logoHits(entry: LogoEntry, folded: string): number {
  return entry.words.filter((w) => folded.includes(` ${w} `)).length
}

export function isCustomSvgIcon(spec: string | undefined): boolean {
  return !!spec && spec.startsWith('svg:')
}

export function isSimpleLogoIcon(spec: string | undefined): boolean {
  return !!spec && spec.startsWith('si:')
}

export type ParsedCourseIcon =
  | { kind: 'lucide'; name: string }
  | { kind: 'simple'; slug: string }
  | { kind: 'svg'; svg: string }

/** Parse a stored course icon string (or fallback suggestion) into its kind. */
export function parseCourseIcon(spec: string): ParsedCourseIcon {
  if (spec.startsWith('svg:')) return { kind: 'svg', svg: spec.slice(4) }
  if (spec.startsWith('si:')) return { kind: 'simple', slug: spec.slice(3) }
  return { kind: 'lucide', name: spec || FALLBACK }
}

/** Human-readable display title for a Simple Icons slug. */
export function logoTitle(slug: string): string {
  const known = logoBySlug.get(slug)
  if (known) return known.title
  return slug
    .replace(/dotjs$/i, '.js')
    .replace(/dot/g, '.')
    .replace(/-/g, ' ')
    .replace(/\b\w/g, (c) => c.toUpperCase())
}

/** Sanitise an inline SVG string for safe rendering inside CourseIcon. */
export function sanitizeCourseSvg(svg: string): string {
  return DOMPurify.sanitize(svg, {
    USE_PROFILES: { svg: true, svgFilters: false },
    FORBID_TAGS: ['script', 'foreignObject', 'image', 'iframe', 'object', 'embed', 'use', 'style'],
    FORBID_ATTR: ['onload', 'onerror', 'onclick', 'onmouseover', 'href', 'xlink:href'],
  })
}

/** The icon for a title when the course has none. Prefers exact tech logos, then subject icons. */
export function suggestIcon(title: string, short = ''): string {
  const t = fold(`${title} ${short}`)
  for (const l of POPULAR_LOGOS) {
    if (logoHits(l, t) > 0) return `si:${l.slug}`
  }
  for (const s of SUBJECT_ICONS) {
    if (hits(s.words, t) > 0) return s.icon.slice('i-lucide-'.length)
  }
  return FALLBACK
}

/**
 * The icons worth showing for a title, best first: matching real logos first,
 * then matching Lucide subjects by keyword hits. The fallback only shows when
 * nothing matches.
 */
export function rankIcons(title: string, short = '', limit = 7): string[] {
  const t = fold(`${title} ${short}`)
  const matchedLogos = POPULAR_LOGOS
    .map((l) => ({ id: `si:${l.slug}`, n: logoHits(l, t) }))
    .filter((x) => x.n > 0)
    .sort((a, b) => b.n - a.n)
  const matchedSubjects = SUBJECT_ICONS
    .map((s) => ({ id: s.icon.slice('i-lucide-'.length), n: hits(s.words, t) }))
    .filter((x) => x.n > 0)
  if (matchedSubjects.length > 1) {
    const first = matchedSubjects[0].id
    matchedSubjects.sort((a, b) => b.n - a.n)
    const i = matchedSubjects.findIndex((x) => x.id === first)
    if (i > 0) matchedSubjects.unshift(...matchedSubjects.splice(i, 1))
  }
  const combined = [...matchedLogos, ...matchedSubjects].map((x) => x.id)
  if (!combined.length) return [FALLBACK]
  return combined.slice(0, limit)
}

/** Resolved icon spec for a course (stored value or title suggestion). */
export function resolvedCourseIcon(c: { icon?: string; title: string; short?: string }): string {
  return c.icon || suggestIcon(c.title, c.short)
}

/** Full Iconify name of a course's icon (for Lucide or Simple Icons). */
export function courseIcon(c: { icon?: string; title: string; short?: string }): string {
  const parsed = parseCourseIcon(resolvedCourseIcon(c))
  if (parsed.kind === 'simple') return `i-si-${parsed.slug}`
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
