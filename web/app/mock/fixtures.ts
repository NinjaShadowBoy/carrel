// Realistic fixtures for the dev-only mock API (VITE_MOCK=1).
import type {
  AppInfo,
  Attempt,
  AttemptItem,
  CourseCandidate,
  CourseDetail,
  ExamSummary,
  Glossary,
  GuestInfo,
  Job,
  LearningRecord,
  LessonDetail,
  Manifest,
  PackageKind,
  PendingPackage,
  ReferenceEntry,
  RemoteStatus,
  Syllabus,
  Thread,
  UsageReport,
} from '../api/types'
import type { AnalyticsEvent } from '../api/analytics'

const ago = (min: number) => new Date(Date.now() - min * 60000).toISOString()
const day = (d: number) => new Date(Date.now() + d * 86400000).toISOString().slice(0, 10)

export const appInfo: AppInfo = {
  version: '0.1.0-dev',
  library: { path: 'C:\\Users\\learner\\Studies', name: 'Studies' },
  recent_libraries: ['C:\\Users\\learner\\Studies', 'D:\\Archive\\Licence 2024'],
  settings: { ui_lang: 'en', theme: 'system', provider: 'claude', model: '', auto_grade: true, max_parallel_jobs: 2, guest_daily_ai: 20 },
  routing: {
    tiers: ['fast', 'balanced', 'deep'],
    job_tiers: { 'thread.answer': 'balanced', 'exam.grade': 'deep', 'materials.classify': 'fast', 'materials.digest': 'balanced', 'lesson.create': 'deep', 'course.plan': 'balanced' },
    tier_models: {
      claude: { fast: 'haiku', balanced: 'sonnet', deep: 'opus' },
      opencode: { fast: 'opencode/deepseek-v4.1-flash-free', balanced: 'opencode/glm-5.3-flash-free', deep: 'opencode/minimax-m3.1-flash-free' },
      antigravity: { fast: 'gemini-3.8-flash-low', balanced: 'gemini-3.8-flash-medium', deep: 'gemini-3.8-flash-high' },
      copilot: { fast: 'gpt-4.1', balanced: 'gpt-4.1', deep: 'gpt-4.1' },
      codex: { fast: 'gpt-5.4', balanced: 'gpt-5.4', deep: 'gpt-5.4' },
      kilo: { fast: 'kilo/kilo-auto/free', balanced: 'kilo/kilo-auto/free', deep: 'kilo/kilo-auto/free' },
      cursor: { fast: '', balanced: '', deep: '' },
      cline: { fast: '', balanced: '', deep: '' },
      kiro: { fast: '', balanced: '', deep: '' },
    },
    codex_effort: { fast: 'low', balanced: 'medium', deep: 'high' },
    default_fallbacks: {
      fast: [
        { provider: 'claude', model: 'haiku' },
        { provider: 'codex', model: '' },
        { provider: 'antigravity', model: 'gemini-3.8-flash-low' },
        { provider: 'cursor', model: '' },
        { provider: 'copilot', model: '' },
        { provider: 'kiro', model: '' },
        { provider: 'cline', model: '' },
        { provider: 'kilo', model: 'kilo/kilo-auto/free' },
        { provider: 'opencode', model: 'opencode/deepseek-v4.1-flash-free' },
      ],
      balanced: [
        { provider: 'claude', model: 'sonnet' },
        { provider: 'codex', model: '' },
        { provider: 'antigravity', model: 'gemini-3.8-flash-high' },
        { provider: 'cursor', model: '' },
        { provider: 'copilot', model: '' },
        { provider: 'kiro', model: '' },
        { provider: 'cline', model: '' },
        { provider: 'kilo', model: 'kilo/kilo-auto/free' },
        { provider: 'opencode', model: 'opencode/glm-5.3-flash-free' },
      ],
      deep: [
        { provider: 'claude', model: 'opus' },
        { provider: 'codex', model: '' },
        { provider: 'antigravity', model: 'claude-opus-4-6-thinking' },
        { provider: 'cursor', model: '' },
        { provider: 'copilot', model: '' },
        { provider: 'kiro', model: '' },
        { provider: 'cline', model: '' },
        { provider: 'kilo', model: 'kilo/kilo-auto/free' },
        { provider: 'opencode', model: 'opencode/minimax-m3.1-flash-free' },
      ],
    },
  },
  providers: [
    { id: 'antigravity', name: 'Antigravity', available: true, path: 'C:\\Users\\learner\\AppData\\Local\\agy\\bin\\agy.exe', version: '1.5.9', models: ['gemini-3.8-flash-high', 'claude-opus-4-6-thinking'], install_cmd: 'npm install -g @google/antigravity', login_cmd: 'agy install', doc_url: 'https://antigravity.google/' },
    { id: 'claude', name: 'Claude Code', available: true, path: 'C:\\Users\\learner\\.local\\bin\\claude.exe', version: '2.3.1', models: ['opus', 'sonnet', 'haiku'], install_cmd: 'npm install -g @anthropic-ai/claude-code', login_cmd: 'claude login', doc_url: 'https://claude.com/claude-code' },
    { id: 'codex', name: 'Codex', available: false, models: ['gpt-5.4', 'gpt-5.4-mini'], install_cmd: 'npm install -g @openai/codex', login_cmd: 'codex login', doc_url: 'https://openai.com/codex' },
    { id: 'opencode', name: 'OpenCode', available: true, path: 'C:\\Users\\learner\\AppData\\Roaming\\npm\\opencode.cmd', version: '1.2.4', models: ['opencode/glm-5.3-flash-free', 'opencode/deepseek-v4.1-flash-free', 'opencode/minimax-m3.1-flash-free', 'anthropic/claude-sonnet-5', 'anthropic/claude-haiku-4-5', 'google/gemini-3-flash', 'openrouter/~anthropic/claude-fable-latest', 'openrouter/deepseek/deepseek-v4-flash', 'openrouter/meta-llama/llama-4-maverick', 'openrouter/z-ai/glm-5.3-flash', 'openrouter/qwen/qwen3-max'], install_cmd: 'npm install -g opencode', login_cmd: 'opencode auth login', doc_url: 'https://opencode.ai/' },
  ],
  plantuml: { java: true, java_version: '21.0.4', jar: false },
  tools: {
    d2: { installed: true, managed: true, version: '0.7.0' },
    pdf: { installed: true, backend: 'poppler', managed: true, version: '25.03.0', auto_installable: true },
  },
}

// ---------------------------------------------------------------- GDGE (bilingual, materials)
const gdgeSyllabus: Syllabus = {
  modules: [
    {
      id: 'eval',
      title: { en: 'Query evaluation', fr: 'Évaluation de requêtes' },
      lessons: [
        { id: '0001-query-plans', title: { en: 'From SQL to a physical plan', fr: 'Du SQL au plan physique' }, summary: { en: 'Logical and physical operators, and why the optimiser rewrites your query.', fr: 'Opérateurs logiques et physiques, et pourquoi l’optimiseur réécrit votre requête.' }, concepts: ['logical-plan', 'physical-plan'], sources: ['1-QueryEvaluation.pdf p.3-12'], status: 'done', langs: ['en', 'fr'] },
        { id: '0002-join-algorithms', title: { en: 'Join algorithms and their cost', fr: 'Algorithmes de jointure et leur coût' }, summary: { en: 'Nested loops, sort-merge and hash joins, costed in page reads.', fr: 'Boucles imbriquées, tri-fusion et hachage, chiffrés en lectures de pages.' }, concepts: ['nested-loop-join', 'hash-join'], sources: ['1-QueryEvaluation.pdf p.13-30'], status: 'done', langs: ['en'] },
      ],
    },
    {
      id: 'tx',
      title: { en: 'Distributed transactions', fr: 'Transactions distribuées' },
      lessons: [
        { id: '0003-acid-distributed', title: { en: 'ACID across several sites', fr: 'ACID sur plusieurs sites' }, summary: { en: 'What atomicity means when a transaction touches three machines.' }, concepts: ['global-atomicity'], sources: ['5-DistributedTransactions.pdf p.4-15'], status: 'ready', langs: ['en'] },
        { id: '0004-two-phase-commit', title: { en: 'Two-phase commit', fr: 'Validation à deux phases' }, summary: { en: 'The protocol, its messages, and why it blocks when the coordinator fails.', fr: 'Le protocole, ses messages, et pourquoi il bloque quand le coordinateur tombe.' }, concepts: ['two-phase-commit', '2pc-blocking'], sources: ['5-DistributedTransactions.pdf p.24-27'], status: 'reading', langs: ['en', 'fr'] },
        { id: '0005-three-phase-commit', title: { en: 'Three-phase commit and Paxos commit', fr: 'Validation à trois phases et Paxos' }, summary: { en: 'Removing the blocking window, and what it costs.', fr: 'Supprimer la fenêtre de blocage, et ce que cela coûte.' }, concepts: ['3pc', 'paxos-commit'], sources: ['5-DistributedTransactions.pdf p.28-35'], status: 'planned', langs: [] },
      ],
    },
    {
      id: 'cache',
      title: { en: 'Query caching', fr: 'Cache de requêtes' },
      lessons: [
        { id: '0006-semantic-caching', title: { en: 'Semantic caching', fr: 'Cache sémantique' }, summary: { en: 'Answering a query from the results of previous ones.' }, concepts: ['semantic-cache'], sources: ['4-QueryCaching.pdf'], status: 'planned', langs: [], skipped: true },
        { id: '0007-cache-invalidation', title: { en: 'Invalidation strategies', fr: 'Stratégies d’invalidation' }, concepts: ['cache-invalidation'], status: 'planned', langs: [], skipped: true },
      ],
    },
  ],
}

export const courses: CourseDetail[] = [
  {
    id: 'GDGE',
    title: 'Gestion de données à grande échelle',
    short: 'GDGE',
    color: '#2e6bd6',
    languages: ['fr', 'en'],
    primary_language: 'en',
    mode: 'materials',
    materials: ['*.pdf'],
    restricted: false,
    level: 'Master 1 engineering student',
    exam_date: day(41),
    created: ago(60 * 24 * 12),
    stats: { lessons_planned: 7, lessons_ready: 4, lessons_done: 2, concepts: 11, due: 4, mastery: 0.38, last_score: 13.5 },
    next_lesson: { id: '0004-two-phase-commit', title: { en: 'Two-phase commit', fr: 'Validation à deux phases' }, status: 'reading' },
    daily_target: { days_left: 41, lessons_left: 3, lessons_today: 1, due_today: 4, reviews_today: 4, minutes_today: 23, exam_date: day(41), status: 'on_track' },
    running_jobs: 1,
    mission:
      '## Why\nCompulsory course of my engineering degree; distributed systems are what I want to work on.\n\n## Goal\nPass the January written exam with 14/20 or more, and be able to explain 2PC and its failure modes without notes.\n\n## Constraints\n2-hour written exam, no documents. About 5 hours a week.\n\n## Level\nMaster 1, comfortable with SQL, rusty on probability.',
    syllabus: gdgeSyllabus,
    weak_concepts: [
      { id: '2pc-blocking', title: { en: 'Why 2PC is blocking', fr: 'Pourquoi 2PC est bloquant' }, box: 0, lapses: 2, confident_error: true, lessons: ['0004-two-phase-commit'] },
      { id: 'hash-join', title: { en: 'Cost of a hash join', fr: 'Coût d’une jointure par hachage' }, box: 1, lapses: 1, confident_error: false, lessons: ['0002-join-algorithms'] },
    ],
  },
  {
    id: 'Contract law',
    title: 'Droit des contrats',
    short: 'DROIT201',
    color: '#c0562b',
    languages: ['fr'],
    primary_language: 'fr',
    mode: 'sources',
    materials: [],
    restricted: false,
    level: 'Licence 2',
    exam_date: day(9),
    created: ago(60 * 24 * 30),
    stats: { lessons_planned: 9, lessons_ready: 6, lessons_done: 5, concepts: 18, due: 7, mastery: 0.61, last_score: 15 },
    next_lesson: { id: '0006-vices-du-consentement', title: 'Les vices du consentement', status: 'ready' },
    daily_target: { days_left: 9, lessons_left: 4, lessons_today: 1, due_today: 7, reviews_today: 7, minutes_today: 29, exam_date: day(9), status: 'on_track' },
    running_jobs: 0,
    mission: '## Why\nPartiel de L2.\n\n## Goal\nAvoir 15.\n\n## Constraints\nExamen de 3 heures, cas pratique.',
    syllabus: {
      modules: [
        {
          id: 'formation',
          title: 'La formation du contrat',
          lessons: [
            { id: '0001-offre-acceptation', title: 'Offre et acceptation', concepts: ['offre'], status: 'done', langs: ['fr'] },
            { id: '0006-vices-du-consentement', title: 'Les vices du consentement', summary: 'Erreur, dol, violence : conditions et sanctions.', concepts: ['erreur', 'dol'], status: 'ready', langs: ['fr'] },
          ],
        },
      ],
    },
    weak_concepts: [],
  },
  {
    id: 'Art history',
    title: 'Baroque painting, slowly',
    short: 'ART',
    color: '#8a3f9e',
    languages: ['en'],
    primary_language: 'en',
    mode: 'mixed',
    materials: [],
    restricted: false,
    level: 'Self-learner, beginner',
    created: ago(20),
    stats: { lessons_planned: 0, lessons_ready: 0, lessons_done: 0, concepts: 0, due: 0, mastery: 0 },
    running_jobs: 1,
    mission: '## Why\nI want to understand what I see in museums.',
    syllabus: { modules: [] },
    weak_concepts: [],
  },
]

export const candidates: CourseCandidate[] = [
  { folder: 'Cloud Fundamentals', has_files: true, restricted: false },
  { folder: 'Network security', has_files: true, restricted: true },
  { folder: 'Statistics', has_files: false, restricted: false },
]

// ---------------------------------------------------------------- lesson content
const LESSON_EN = String.raw`Two-phase commit (2PC) is how a distributed database makes a transaction **atomic** across several sites: either every participant commits, or none does. It is the protocol behind most "distributed transaction" buttons you will meet, and the exam asks about it every year.

## The two phases

A *coordinator* runs the protocol; the sites that hold data are the *participants*.

1. **Voting phase.** The coordinator sends PREPARE to every participant. Each one writes its changes and a *ready* record to its log, then votes YES, or votes NO and aborts.
2. **Decision phase.** If every vote is YES, the coordinator logs COMMIT and tells everyone; otherwise it logs ABORT. Participants apply the decision and acknowledge.

` + '```diagram\n{"src": "2pc-sequence", "caption": "Messages of a successful two-phase commit", "kind": "sequence"}\n```' + String.raw`

With $n$ participants, a successful run costs $4n$ messages and two forced log writes per site, so the latency is roughly

$$
T_{2PC} \approx 2\,\text{RTT} + 2\,t_{\text{force}}
$$

where $t_{\text{force}}$ is the time to force a log record to disk.

> [!NOTE]
> A participant that voted YES has given up its right to abort on its own. Until it hears the decision, it must keep its locks.

## Why 2PC blocks

If the coordinator fails after the participants voted YES but before they hear the decision, they cannot tell whether it decided COMMIT or ABORT. They are *uncertain*, and they wait, holding their locks, until the coordinator recovers. This is the **blocking** problem.

> [!WARNING]
> Blocking is not about a participant crashing before it votes: in that case the coordinator simply aborts.

| Failure | When | Outcome |
|---|---|---|
| Participant | before voting | coordinator aborts |
| Coordinator | before sending PREPARE | nothing happened |
| Coordinator | after YES votes, before decision | participants **block** |

> [!EXAM]
> Expect a timeline question: given who crashed and when, say what each site does and whether it blocks. Justify with the log records.

` + '```quiz\n{"id": "q1", "concept": "2pc-blocking", "format": "mcq", "prompt": "When does a participant in 2PC block?", "options": ["When it crashes before voting", "When it voted YES and the coordinator fails before the decision reaches it", "When another participant votes NO", "When the network drops a PREPARE message"], "key": 1, "explanation": "Only a participant that voted YES is uncertain: it can neither commit nor abort on its own."}\n```' + String.raw`

## Check yourself

` + '```quiz\n{"id": "q2", "concept": "two-phase-commit", "format": "multi", "prompt": "Which records does a participant force to its log during a successful 2PC?", "options": ["ready (before voting YES)", "commit (after hearing the decision)", "begin (when the transaction starts)", "end (after the coordinator forgets the transaction)"], "key": [0, 1], "explanation": "The *ready* and *commit* records must survive a crash; *begin* and *end* need not be forced."}\n```' + '\n\n```quiz\n{"id": "q3", "concept": "2pc-blocking", "format": "truefalse", "prompt": "Adding a timeout on participants removes the blocking problem.", "key": false, "explanation": "After a timeout an uncertain participant still cannot decide alone; it can only ask the others, who may be just as uncertain."}\n```' + '\n\n```quiz\n{"id": "q4", "concept": "2pc-blocking", "format": "short", "prompt": "In two sentences, explain why a participant cannot simply abort when it times out after voting YES.", "model_answer": "By voting YES it promised to commit if asked; the coordinator may already have decided COMMIT and told other sites. Aborting alone could leave the sites with different outcomes, breaking atomicity."}\n```' + String.raw`

## Next

Three-phase commit removes the blocking window at the price of an extra round. Read [slides 24–27](source:5-DistributedTransactions.pdf#page=24) before the next lesson.

> [!SOURCE]
> Özsu & Valduriez, *Principles of Distributed Database Systems*, ch. 10. Course slides [p. 24](source:5-DistributedTransactions.pdf#page=24).
`

const LESSON_FR = String.raw`La validation à deux phases (2PC) permet à une base de données répartie de rendre une transaction **atomique** sur plusieurs sites : soit tous les participants valident, soit aucun.

## Les deux phases

Un *coordinateur* conduit le protocole ; les sites qui détiennent les données sont les *participants*.

1. **Phase de vote.** Le coordinateur envoie PREPARE à chaque participant, qui écrit ses modifications et un enregistrement *prêt* dans son journal, puis vote OUI, ou vote NON et abandonne.
2. **Phase de décision.** Si tous les votes sont OUI, le coordinateur journalise COMMIT et prévient tout le monde ; sinon ABORT.

` + '```diagram\n{"src": "2pc-sequence", "caption": "Messages d’une validation à deux phases réussie", "kind": "sequence"}\n```' + String.raw`

Avec $n$ participants, un déroulement réussi coûte $4n$ messages.

> [!EXAM]
> Attendez-vous à une question de chronologie : qui tombe, quand, et que fait chaque site ?

## Pourquoi 2PC bloque

Si le coordinateur tombe après les votes OUI mais avant que la décision n’arrive, les participants sont *incertains* et attendent en gardant leurs verrous.

` + '```quiz\n{"id": "q1", "concept": "2pc-blocking", "format": "mcq", "prompt": "Quand un participant bloque-t-il ?", "options": ["Quand il tombe avant de voter", "Quand il a voté OUI et que le coordinateur tombe avant la décision", "Quand un autre participant vote NON", "Quand le réseau perd un PREPARE"], "key": 1, "explanation": "Seul un participant qui a voté OUI est incertain."}\n```' + String.raw`

## Suite

Lire les [diapos 24 à 27](source:5-DistributedTransactions.pdf#page=24).
`

const threads: Thread[] = [
  {
    id: 't-1',
    kind: 'ask',
    lang: 'en',
    anchor: { quote: 'they cannot tell whether it decided COMMIT or ABORT', prefix: 'hear the decision, ', suffix: '. They are uncertain' },
    status: 'answered',
    messages: [
      { role: 'learner', text: 'Why can’t the participants just ask each other?', at: ago(50) },
      {
        role: 'tutor',
        text: 'They can, and that is the **cooperative termination** protocol. It helps when at least one participant already knows the decision, or voted NO.\n\nIt fails in the worst case: if *every* participant voted YES and none has heard the decision, asking each other teaches them nothing.\n\n```diagram\n{"src": "t-1-1", "caption": "Cooperative termination: everyone is uncertain"}\n```',
        at: ago(49),
        job: 'j-old-1',
      },
    ],
    created: ago(50),
  },
  {
    id: 't-2',
    kind: 'example',
    lang: 'en',
    anchor: { quote: 'two forced log writes per site', prefix: 'messages and ', suffix: ', so the latency' },
    status: 'pending',
    messages: [{ role: 'learner', text: 'Give me a concrete example of this.', at: ago(1) }],
    created: ago(1),
  },
  {
    id: 't-3',
    kind: 'diagram',
    lang: 'en',
    anchor: { quote: 'it must keep its locks', prefix: 'the decision, ', suffix: '.' },
    status: 'error',
    error: 'PlantUML is not installed, so the diagram could not be drawn.',
    messages: [{ role: 'learner', text: 'Draw a diagram of this.', at: ago(30) }],
    created: ago(30),
  },
  {
    id: 't-4',
    kind: 'ask',
    lang: 'en',
    anchor: null,
    status: 'answered',
    messages: [
      { role: 'learner', text: 'Is 2PC used in real systems today, or only in textbooks?', at: ago(200) },
      { role: 'tutor', text: 'It is very much used: XA transactions in Java EE, PostgreSQL’s `PREPARE TRANSACTION`, and the commit of Spanner and CockroachDB, which run 2PC over replicated (Paxos or Raft) groups so a coordinator failure does not block.', at: ago(199) },
    ],
    created: ago(200),
  },
  {
    id: 't-5',
    kind: 'explain',
    lang: 'en',
    anchor: { quote: 'a sentence that was rewritten since', prefix: '', suffix: '' },
    status: 'answered',
    messages: [
      { role: 'learner', text: 'I don’t get this. Explain it differently.', at: ago(3000) },
      { role: 'tutor', text: 'Think of a wedding: the officiant asks both people, and only once both said yes does the marriage happen.', at: ago(2999) },
    ],
    created: ago(3000),
  },
]

export const lessons: Record<string, LessonDetail> = {
  'GDGE/0004-two-phase-commit': {
    meta: {
      id: '0004-two-phase-commit',
      module: 'tx',
      title: { en: 'Two-phase commit', fr: 'Validation à deux phases' },
      concepts: ['two-phase-commit', '2pc-blocking'],
      minutes: 15,
      primary_source: { title: 'Özsu & Valduriez, ch. 10', url: 'source:5-DistributedTransactions.pdf#page=24' },
      created: ago(60 * 24 * 2),
      generated_by: { provider: 'claude', model: 'opus' },
    },
    status: 'reading',
    content: { en: LESSON_EN, fr: LESSON_FR },
    threads,
    progress: { status: 'reading', opened: ago(60), quiz: { q1: { answer: 1, correct: true, at: ago(40) } } },
    concepts: [
      { id: 'two-phase-commit', title: { en: 'Two-phase commit', fr: 'Validation à deux phases' }, box: 2, due: day(3) },
      { id: '2pc-blocking', title: { en: 'Why 2PC is blocking', fr: 'Pourquoi 2PC est bloquant' }, box: 0, due: day(0) },
    ],
  },
  'GDGE/0003-acid-distributed': {
    meta: { id: '0003-acid-distributed', module: 'tx', title: { en: 'ACID across several sites' }, concepts: ['global-atomicity'], minutes: 10 },
    status: 'ready',
    content: { en: '## Global atomicity\n\nA distributed transaction is a set of *subtransactions*, one per site. **Global atomicity** means they all commit or all abort.\n\n> [!TIP]\n> Keep the bank-transfer example in mind: debit in Paris, credit in Lyon.\n' },
    threads: [],
    progress: { status: 'new', quiz: {} },
    concepts: [{ id: 'global-atomicity', title: { en: 'Global atomicity', fr: 'Atomicité globale' } }],
  },
}

export function diagramSvg(name: string): string {
  const w = 640
  const lane = (x: number, label: string) =>
    `<text x="${x}" y="28" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="14" font-weight="600" fill="#1f2937">${label}</text><line x1="${x}" y1="40" x2="${x}" y2="330" stroke="#94a3b8" stroke-dasharray="4 4"/>`
  const msg = (y: number, x1: number, x2: number, label: string, color = '#2e6bd6') =>
    `<line x1="${x1}" y1="${y}" x2="${x2}" y2="${y}" stroke="${color}" stroke-width="1.6" marker-end="url(#a)"/><text x="${(x1 + x2) / 2}" y="${y - 6}" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="12" fill="#334155">${label}</text>`
  const title = name.startsWith('t-') ? 'Cooperative termination' : 'Two-phase commit'
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} 350" width="${w}" height="350"><defs><marker id="a" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z" fill="#2e6bd6"/></marker></defs><rect width="${w}" height="350" fill="#fff"/><text x="12" y="345" font-family="Segoe UI, sans-serif" font-size="10" fill="#94a3b8">${title}</text>${lane(120, 'Coordinator')}${lane(360, 'Participant A')}${lane(540, 'Participant B')}${msg(80, 120, 356, 'PREPARE')}${msg(100, 120, 536, 'PREPARE')}${msg(150, 360, 124, 'YES', '#2f7d4f')}${msg(170, 540, 124, 'YES', '#2f7d4f')}<rect x="70" y="190" width="100" height="26" rx="3" fill="#eef2ff" stroke="#2e6bd6"/><text x="120" y="207" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="12">log COMMIT</text>${msg(240, 120, 356, 'COMMIT')}${msg(260, 120, 536, 'COMMIT')}${msg(300, 360, 124, 'ACK', '#64748b')}${msg(315, 540, 124, 'ACK', '#64748b')}</svg>`
}

// ---------------------------------------------------------------- glossary, sources, records, reference
export const glossary: Glossary = {
  terms: [
    { id: '2pc', term: { fr: 'validation à deux phases', en: 'two-phase commit' }, definition: { en: 'Atomic commitment protocol: a voting phase, then a decision phase run by a coordinator.', fr: 'Protocole de validation atomique : une phase de vote, puis une phase de décision menée par un coordinateur.' }, lessons: ['0004-two-phase-commit'], source: '5-DistributedTransactions.pdf p.24' },
    { id: 'coordinator', term: { fr: 'coordinateur', en: 'coordinator' }, definition: { en: 'The site that collects the votes and decides the outcome of a distributed transaction.' }, lessons: ['0004-two-phase-commit'] },
    { id: 'blocking', term: { fr: 'blocage', en: 'blocking' }, definition: { en: 'A participant that voted YES waits, holding its locks, until it learns the decision.', fr: 'Un participant qui a voté OUI attend, verrous tenus, de connaître la décision.' }, lessons: ['0004-two-phase-commit'] },
    { id: 'hash-join', term: { fr: 'jointure par hachage', en: 'hash join' }, definition: { en: 'Join that builds a hash table on the smaller input, then probes it with the other; costs about $3(M+N)$ page I/Os when partitioning.' }, lessons: ['0002-join-algorithms'], source: '1-QueryEvaluation.pdf p.24' },
  ],
}

export const resources = `# Sources for GDGE

## Course files

| File | Covers | Modules |
|---|---|---|
| [1-QueryEvaluation.pdf](source:1-QueryEvaluation.pdf) | operators, join costs | eval |
| [5-DistributedTransactions.pdf](source:5-DistributedTransactions.pdf) | 2PC, 3PC, recovery | tx |

## Outside sources

- **Özsu & Valduriez**, *Principles of Distributed Database Systems*, 4th ed., ch. 10. Trust: high. The course follows it closely.
- [PostgreSQL docs: PREPARE TRANSACTION](https://www.postgresql.org/docs/current/sql-prepare-transaction.html). Trust: high. A real 2PC participant.
`

export const records: LearningRecord[] = [
  { id: '0001', title: '0001 Comfortable with join costs', date: day(-6), markdown: 'Scored 4/4 on join cost questions. Next lessons can assume page-I/O cost models.' },
  { id: '0002', title: '0002 Confuses blocking with participant failure', date: day(-1), markdown: 'Confident error on 2PC blocking (exam 20261113). Next lesson opens with the timeline of a coordinator crash.' },
]

export const references: ReferenceEntry[] = [
  { slug: 'commit-protocols', title: 'Commit protocols compared', langs: ['en', 'fr'] },
  { slug: 'join-costs', title: 'Join cost formulas', langs: ['en'] },
]
export const referenceMd: Record<string, string> = {
  'commit-protocols': '# Commit protocols compared\n\n| Protocol | Rounds | Blocks? |\n|---|---|---|\n| 2PC | 2 | yes, on coordinator failure |\n| 3PC | 3 | no (synchronous network) |\n| Paxos commit | 2 + consensus | no |\n\n> [!EXAM]\n> Know the message count: $4n$ for 2PC, $6n$ for 3PC.\n',
  'join-costs': '# Join cost formulas\n\n- Block nested loops: $M + \\lceil M / (B-2) \\rceil \\cdot N$\n- Sort-merge: $3(M+N)$ with enough buffers\n- Grace hash: $3(M+N)$\n',
}

// ---------------------------------------------------------------- exam
export const examSummary: ExamSummary = {
  course: 'GDGE',
  topics: [
    { id: 'eval', title: { en: 'Query evaluation', fr: 'Évaluation de requêtes' }, concepts: 4, mastery: 0.55, seen: 4, due: 1 },
    { id: 'tx', title: { en: 'Distributed transactions', fr: 'Transactions distribuées' }, concepts: 5, mastery: 0.2, seen: 3, due: 3 },
    { id: 'cache', title: { en: 'Query caching', fr: 'Cache de requêtes' }, concepts: 2, mastery: 0, seen: 0, due: 0 },
  ],
  concepts: [
    { id: 'logical-plan', title: { en: 'Logical vs physical plan' }, topic: 'eval', variants: 3, box: 3, lapses: 0, seen: 3, confident_error: false, due: day(9), last_r: 1, lessons: ['0001-query-plans'] },
    { id: 'hash-join', title: { en: 'Cost of a hash join', fr: 'Coût d’une jointure par hachage' }, topic: 'eval', variants: 3, box: 1, lapses: 1, seen: 2, confident_error: false, due: day(0), last_r: 0.5, lessons: ['0002-join-algorithms'] },
    { id: 'two-phase-commit', title: { en: 'Two-phase commit', fr: 'Validation à deux phases' }, topic: 'tx', variants: 4, box: 2, lapses: 0, seen: 2, confident_error: false, due: day(3), last_r: 0.83, lessons: ['0004-two-phase-commit'] },
    { id: '2pc-blocking', title: { en: 'Why 2PC is blocking', fr: 'Pourquoi 2PC est bloquant' }, topic: 'tx', variants: 3, box: 0, lapses: 2, seen: 2, confident_error: true, due: day(0), last_r: 0.2, lessons: ['0004-two-phase-commit'] },
    { id: 'semantic-cache', title: { en: 'Semantic caching' }, topic: 'cache', variants: 2, last_r: null, lessons: ['0006-semantic-caching'] },
  ],
  attempts: [
    { id: '20261114-0910-c3d4', created: ago(300), kind: 'exam', mode: 'paper', status: 'submitted', items: 6, limit_min: 25, duration_min: 23.5, score: { pts: 4, max: 14, on20: 5.71, pending_items: 4 }, lang: 'en' },
    { id: '20261113-1802-ab12', created: ago(60 * 20), kind: 'exam', mode: 'screen', status: 'graded', items: 5, limit_min: 20, duration_min: 17.2, score: { pts: 9.5, max: 14, on20: 13.57, pending_items: 0 }, lang: 'en' },
    { id: '20261110-2030-ee01', created: ago(60 * 24 * 4), kind: 'relearn', mode: 'screen', status: 'graded', items: 2, limit_min: 6, duration_min: 5, score: { pts: 4, max: 4, on20: 20, pending_items: 0 } },
  ],
  calibration: { sure: { n: 9, mean: 0.71 }, unsure: { n: 6, mean: 0.55 }, guess: { n: 2, mean: 0.25 } },
  due: 4,
  new: 3,
  total: 11,
  closed_concepts: 6,
}

const gradedItems: AttemptItem[] = [
  {
    n: 1, concept: '2pc-blocking', concept_title: { en: 'Why 2PC is blocking', fr: 'Pourquoi 2PC est bloquant' }, topic: 'tx', variant: '2pc-blocking.a', points: 3,
    sources: ['5-DistributedTransactions.pdf p.27'],
    q: {
      id: '2pc-blocking.a', format: 'pick_false', level: 2, minutes: 3,
      prompt: { en: 'Which statement about two-phase commit is FALSE?', fr: 'Quelle affirmation sur la validation à deux phases est FAUSSE ?' },
      options: [
        { en: 'A participant that voted YES cannot abort on its own.', fr: 'Un participant qui a voté OUI ne peut pas abandonner seul.' },
        { en: 'The coordinator forces a COMMIT record before sending COMMIT.', fr: 'Le coordinateur force un enregistrement COMMIT avant d’envoyer COMMIT.' },
        { en: 'A participant crash before voting blocks the other participants.', fr: 'La panne d’un participant avant son vote bloque les autres.' },
        { en: 'Blocking can last until the coordinator recovers.', fr: 'Le blocage peut durer jusqu’au redémarrage du coordinateur.' },
      ],
      key: 2, choice_points: 1,
      rubric: [
        { id: 'r1', pts: 1, point: { en: 'States that the coordinator then aborts the transaction (no one is uncertain).', fr: 'Indique que le coordinateur abandonne alors la transaction.' } },
        { id: 'r2', pts: 1, point: { en: 'Locates blocking after YES votes and before the decision arrives.', fr: 'Situe le blocage après les votes OUI et avant la décision.' } },
      ],
      model_answer: { en: 'C is false: if a participant crashes before voting, the coordinator times out and aborts; nobody is uncertain. Blocking happens only when participants voted YES and the coordinator fails before they learn the decision.' },
    },
    answer: { choice: 0, text: 'A is false because a participant can always abort if it times out.', confidence: 'sure', time_ms: 154000 },
    auto: { pts: 0, max: 1 },
    grading: {
      status: 'graded', pts: 0, max: 2,
      points: [
        { id: 'r1', award: 0, evidence: '', comment: 'Not addressed.' },
        { id: 'r2', award: 0, evidence: 'a participant can always abort if it times out', comment: 'This is exactly what a YES voter cannot do.' },
      ],
      feedback: 'You picked the true statement A. After voting YES a participant has promised to commit if asked, so it cannot abort alone. The false statement is C (slides p.27).',
      grader: 'claude', graded_at: ago(60 * 19),
    },
  },
  {
    n: 2, concept: 'hash-join', concept_title: { en: 'Cost of a hash join' }, topic: 'eval', variant: 'hash-join.b', points: 3, sources: ['1-QueryEvaluation.pdf p.24'],
    q: {
      id: 'hash-join.b', format: 'exercise', level: 3, minutes: 6,
      prompt: { en: 'R has 1,000 pages and S has 500 pages; 52 buffer pages are available.\nEstimate the I/O cost of a Grace hash join of R and S, and say whether a second partitioning pass is needed.' },
      rubric: [
        { id: 'r1', pts: 1, point: { en: 'Partitioning cost 2(M+N) = 3,000 I/Os.' } },
        { id: 'r2', pts: 1, point: { en: 'Probing cost M+N = 1,500 I/Os, total 4,500.' } },
        { id: 'r3', pts: 1, point: { en: 'One pass suffices since sqrt(500) < 52.' } },
      ],
      model_answer: { en: 'Partition both (read + write): 2(1000+500) = 3000. Build and probe: 1500. Total 4500 I/Os. Each S partition has about 500/51 ≈ 10 pages, which fits in memory, so one pass is enough.' },
    },
    answer: { text: 'Partitioning: read and write both relations = 3000.\nProbe: read again = 1500.\nTotal 4500. B = 52 > sqrt(500) so OK.', confidence: 'unsure', time_ms: 390000 },
    auto: null,
    grading: {
      status: 'graded', pts: 3, max: 3,
      points: [
        { id: 'r1', award: 1, evidence: 'read and write both relations = 3000', comment: '' },
        { id: 'r2', award: 1, evidence: 'read again = 1500. Total 4500', comment: '' },
        { id: 'r3', award: 1, evidence: 'B = 52 > sqrt(500) so OK', comment: '' },
      ],
      feedback: 'Complete and correct. You can be surer of yourself on this one.', grader: 'claude', graded_at: ago(60 * 19),
    },
    contest: undefined,
  },
  {
    n: 3, concept: 'two-phase-commit', concept_title: { en: 'Two-phase commit' }, topic: 'tx', variant: 'two-phase-commit.c', points: 2, sources: ['5-DistributedTransactions.pdf p.25'],
    q: {
      id: 'two-phase-commit.c', format: 'order', level: 1, minutes: 2,
      prompt: { en: 'Put the steps of a successful 2PC in order.' },
      options: [{ en: 'Coordinator sends PREPARE' }, { en: 'Participants force a ready record and vote YES' }, { en: 'Coordinator forces COMMIT' }, { en: 'Participants commit and acknowledge' }],
      key: [0, 1, 2, 3], choice_points: 2,
      model_answer: { en: 'PREPARE, ready + YES, COMMIT logged, commit + ACK.' },
    },
    answer: { choice: [0, 1, 2, 3], confidence: 'sure', time_ms: 41000 },
    auto: { pts: 2, max: 2 }, grading: null,
  },
  {
    n: 4, concept: 'logical-plan', concept_title: { en: 'Logical vs physical plan' }, topic: 'eval', variant: 'logical-plan.a', points: 3, sources: ['1-QueryEvaluation.pdf p.5'],
    q: {
      id: 'logical-plan.a', format: 'justify_options', level: 2, minutes: 4,
      prompt: { en: 'True or false? Justify each.' },
      options: [{ en: 'A logical plan says which join algorithm to use.' }, { en: 'Two physical plans of the same query return the same rows.' }],
      key: [false, true], choice_points: 1,
      rubric: [{ id: 'r1', pts: 1, point: { en: 'Algorithms belong to the physical plan.' } }, { id: 'r2', pts: 1, point: { en: 'Equivalence of plans preserves the result.' } }],
      model_answer: { en: 'False: algorithms are physical choices. True: the optimiser only considers equivalent plans.' },
    },
    answer: { choice: [false, true], text: 'False, the join algorithm is chosen in the physical plan.\nTrue, all plans are equivalent', confidence: 'sure', time_ms: 120000 },
    auto: { pts: 1, max: 1 },
    grading: {
      status: 'graded', pts: 1.5, max: 2,
      points: [
        { id: 'r1', award: 1, evidence: 'the join algorithm is chosen in the physical plan', comment: '' },
        { id: 'r2', award: 0.5, evidence: 'all plans are equivalent', comment: 'Say equivalent to what: they return the same result.' },
      ],
      feedback: 'Good. The second justification is too vague to earn the full point.', grader: 'claude', graded_at: ago(60 * 19),
    },
    contest: { note: 'Equivalent plans obviously means same result, that is the definition from the slides.', at: ago(60 * 18), resolution: 'Accepted in part: the slides define it, but the rubric asks for the result to be named. Grade kept.' },
  },
  {
    n: 5, concept: 'global-atomicity', concept_title: { en: 'Global atomicity' }, topic: 'tx', variant: 'global-atomicity.a', points: 3, sources: ['5-DistributedTransactions.pdf p.6'],
    q: {
      id: 'global-atomicity.a', format: 'mcq', level: 1, minutes: 2,
      prompt: { en: 'Global atomicity means…' },
      options: [{ en: 'each site commits independently' }, { en: 'all subtransactions commit or all abort' }, { en: 'transactions run one at a time' }],
      key: 1, choice_points: 1,
      rubric: [{ id: 'r1', pts: 2, point: { en: 'Justification mentions all sites reaching the same outcome.' } }],
      model_answer: { en: 'All subtransactions commit, or all abort.' },
    },
    answer: { choice: 1, text: 'all sites same outcome', confidence: 'guess', time_ms: 30000 },
    auto: { pts: 1, max: 1 },
    grading: { status: 'error', error: 'The grader returned no award for rubric point r1.' },
  },
  {
    n: 6, concept: 'hash-join', concept_title: { en: 'Hash join partition trace', fr: 'Trace de partitionnement hash join' }, topic: 'eval', variant: 'hash-join.trace', points: 2, sources: ['1-QueryEvaluation.pdf p.24'],
    q: {
      id: 'hash-join.trace', format: 'code_trace', level: 2, minutes: 2, language: 'python', match: 'trimmed',
      code: 'buckets = {0: [], 1: []}\nfor k in [4, 7, 2, 9]:\n    buckets[k % 2].append(k)\nprint(len(buckets[0]), buckets[1])',
      prompt: { en: 'What exact output does this Python snippet print?', fr: 'Quelle sortie exacte cet extrait Python affiche-t-il ?' },
      key: '2 [7, 9]', choice_points: 2,
      model_answer: { en: 'Even keys (4, 2) land in bucket 0 (count 2); odd keys (7, 9) land in bucket 1, printing `2 [7, 9]`.', fr: 'Les clés paires (4, 2) vont dans le seau 0 (taille 2) ; les clés impaires (7, 9) dans le seau 1, soit `2 [7, 9]`.' },
    },
    answer: { choice: '2 [7, 9]', confidence: 'sure', time_ms: 35000 },
    auto: { pts: 2, max: 2 }, grading: null,
  },
  {
    n: 7, concept: 'two-phase-commit', concept_title: { en: '2PC coordinator decision', fr: 'Décision du coordinateur 2PC' }, topic: 'tx', variant: 'two-phase-commit.parsons', points: 3, sources: ['5-DistributedTransactions.pdf p.25'],
    q: {
      id: 'two-phase-commit.parsons', format: 'parsons', level: 2, minutes: 3, language: 'python', indent: true,
      prompt: { en: 'Assemble the coordinator decision function (including indentation). Leave out the buggy distractor line.', fr: 'Assemblez la fonction de décision du coordinateur (avec indentation). Laissez de côté la ligne piège.' },
      options: [
        'def decide(votes):',
        'if all(v == "YES" for v in votes):',
        'log_force("COMMIT")',
        'return "COMMIT"',
        'log_force("ABORT")',
        'return "ABORT"',
        'if any(v == "YES" for v in votes):',
      ],
      key: [
        { line: 0, indent: 0 },
        { line: 1, indent: 1 },
        { line: 2, indent: 2 },
        { line: 3, indent: 2 },
        { line: 4, indent: 1 },
        { line: 5, indent: 1 },
      ],
      choice_points: 3,
      model_answer: { en: 'Force COMMIT only when all votes are YES; otherwise force ABORT and return ABORT.', fr: 'Forcer COMMIT uniquement si tous les votes sont OUI ; sinon forcer ABORT.' },
    },
    answer: {
      choice: [
        { line: 0, indent: 0 },
        { line: 1, indent: 1 },
        { line: 2, indent: 2 },
        { line: 3, indent: 2 },
        { line: 4, indent: 1 },
        { line: 5, indent: 1 },
      ],
      confidence: 'sure',
      time_ms: 52000,
    },
    auto: { pts: 3, max: 3 }, grading: null,
  },
]

export const attempts: Record<string, Attempt> = {
  '20261121-1015-sp01': {
    id: '20261121-1015-sp01', course: 'GDGE', bank_version: 3, mode: 'screen', kind: 'sprint', lang: 'en', status: 'graded',
    created: ago(45), started: ago(45), finished: ago(41), limit_min: 5,
    items: [gradedItems[5], gradedItems[6], gradedItems[2]].map((it, i) => ({ ...it, n: i + 1 })),
    score: { pts: 7, max: 7, on20: 20, pending_items: 0 },
  },
  '20261113-1802-ab12': {
    id: '20261113-1802-ab12', course: 'GDGE', bank_version: 3, mode: 'screen', kind: 'exam', lang: 'en', status: 'graded',
    created: ago(60 * 20), started: ago(60 * 20 - 1), finished: ago(60 * 20 - 18), limit_min: 20, items: gradedItems,
    score: { pts: 9.5, max: 14, on20: 13.57, pending_items: 0 },
  },
  '20261114-0910-c3d4': {
    id: '20261114-0910-c3d4', course: 'GDGE', bank_version: 3, mode: 'paper', kind: 'exam', lang: 'en', status: 'submitted', needs_transcription: true,
    created: ago(300), started: ago(299), finished: ago(276), limit_min: 25,
    items: gradedItems.slice(0, 3).map((it) => ({ ...it, answer: null, auto: null, grading: it.q.rubric ? { status: 'pending' } : null, contest: undefined })),
    score: { pts: 0, max: 8, on20: 0, pending_items: 3 },
  },
}

/** Public view of a fresh attempt: secret fields removed, has_text set. */
export function freshAttempt(id: string, kind: Attempt['kind'], lang: Attempt['lang'], mode: Attempt['mode'], n = 4): Attempt {
  const pool = kind === 'sprint' ? [gradedItems[5], gradedItems[6], gradedItems[2]] : gradedItems
  const items = pool.slice(0, n).map((it, i) => {
    const { key: _k, rubric, model_answer: _m, explanation: _e, ...q } = it.q
    return { ...it, n: i + 1, q: { ...q, has_text: !!rubric?.length }, sources: [], answer: null, auto: null, grading: null, contest: undefined }
  })
  return {
    id, course: 'GDGE', bank_version: 3, mode, kind, lang, status: 'in_progress', created: new Date().toISOString(), started: null, finished: null,
    limit_min: kind === 'sprint' ? 5 : items.reduce((s, it) => s + (it.q.minutes ?? 3), 0), items,
  }
}

// ---------------------------------------------------------------- jobs
export const jobs: Job[] = [
  {
    id: 'j-thread-2', type: 'thread.answer', course: 'GDGE', params: { lesson: '0004-two-phase-commit', thread: 't-2' },
    title: 'Answering: “two forced log writes per site”', status: 'running', created: ago(1), started: ago(1), provider: 'claude', model: 'opus',
  },
  {
    id: 'j-plan-art', type: 'course.plan', course: 'Art history', params: {},
    title: 'Planning: Baroque painting, slowly', status: 'running', created: ago(3), started: ago(3), provider: 'claude', model: 'opus',
  },
  {
    id: 'j-grade-paper', type: 'exam.grade', course: 'GDGE', params: { attempt: '20261114-0910-c3d4' },
    title: 'Grading exam of 14 Nov', status: 'queued', created: ago(0.5), provider: 'claude', model: 'opus',
  },
  {
    id: 'j-lesson-4', type: 'lesson.create', course: 'GDGE', params: { lesson: '0004-two-phase-commit' },
    title: 'Writing lesson: Two-phase commit', status: 'done', created: ago(60 * 24 * 2), started: ago(60 * 24 * 2), finished: ago(60 * 24 * 2 - 6),
    provider: 'claude', model: 'opus', usage: { input_tokens: 48_200, output_tokens: 6_100, cache_read_tokens: 35_000, turns: 5, cost_usd: 0.32 },
    result: { summary: 'Wrote the lesson in English and French with one sequence diagram, four checks and 9 exam variants for 2 concepts.', changed: ['lessons/0004-two-phase-commit', 'exam/bank.json', 'glossary.json'] },
  },
  {
    id: 'j-ref-1', type: 'reference.create', course: 'Contract law', params: { topic: 'Toutes les nullités' },
    title: 'Reference sheet: Toutes les nullités', status: 'failed', created: ago(90), started: ago(90), finished: ago(85),
    provider: 'claude', model: 'opus', usage: { input_tokens: 9_200, output_tokens: 1_400, turns: 2 },
    error: 'carrel validate reported 2 errors in reference/nullites.fr.md: broken source link.',
  },
]

/** GET /api/usage: what the jobs above add up to, roughly. */
export const usage: UsageReport = {
  total: { input_tokens: 1_234_567, output_tokens: 123_456, cache_read_tokens: 810_000, jobs: 27 },
  by_course: {
    GDGE: { input_tokens: 900_000, output_tokens: 90_000, cache_read_tokens: 810_000, jobs: 20 },
    'Contract law': { input_tokens: 334_567, output_tokens: 33_456, jobs: 7 },
  },
  by_provider: {
    claude: { input_tokens: 1_000_000, output_tokens: 100_000, cache_read_tokens: 810_000, cost_usd: 3.42, jobs: 22 },
    opencode: { input_tokens: 234_567, output_tokens: 23_456, jobs: 5 },
  },
  by_type: {
    'lesson.create': { input_tokens: 800_000, output_tokens: 80_000, cache_read_tokens: 600_000, turns: 12, jobs: 6 },
    'thread.answer': { input_tokens: 300_000, output_tokens: 30_000, turns: 15, jobs: 15 },
    'exam.grade': { input_tokens: 134_567, output_tokens: 13_456, turns: 4, jobs: 4 },
  },
}

export const jobLogs: Record<string, { kind: 'text' | 'tool' | 'error' | 'info'; text: string }[]> = {
  'j-thread-2': [
    { kind: 'info', text: 'Started claude (opus)' },
    { kind: 'tool', text: 'Read lessons/0004-two-phase-commit/lesson.en.md' },
    { kind: 'tool', text: 'Read 5-DistributedTransactions.pdf' },
    { kind: 'text', text: 'Looking for the slide that counts forced writes…' },
  ],
  'j-plan-art': [
    { kind: 'info', text: 'Started claude (opus)' },
    { kind: 'tool', text: 'Read study/mission.md' },
    { kind: 'tool', text: 'WebSearch Baroque painting introductory course syllabus' },
    { kind: 'text', text: 'Drafting four modules: Caravaggio and light, Rubens and movement, the Dutch Golden Age, Velázquez.' },
  ],
  'j-ref-1': [
    { kind: 'tool', text: 'Write reference/nullites.fr.md' },
    { kind: 'tool', text: 'Bash carrel validate' },
    { kind: 'error', text: 'reference/nullites.fr.md:14: source link to a missing file' },
  ],
}

// ---------------------------------------------------------------- phone access (docs/api.md, "Phone access")

export const remoteStatus: RemoteStatus = {
  enabled: true,
  running: true,
  port: 4518,
  local_only: false,
  lan: true,
  hosts: ['carrel'],
  addresses: [
    { url: 'https://carrel-laptop.tailfe5c.ts.net', ip: '', interface: 'Tailscale', kind: 'tailscale-https' },
    { url: 'http://192.168.1.10:4518', ip: '192.168.1.10', interface: 'Wi-Fi', kind: 'lan' },
  ],
  tailscale: {
    installed: true,
    running: true,
    state: 'Running',
    account: 'learner@example.org',
    dns_name: 'carrel-laptop',
    serving: true,
    url: 'https://carrel-laptop.tailfe5c.ts.net',
    phones: [
      { name: 'pixel-8', os: 'Android', online: true },
      { name: 'iphone-ana', os: 'iOS', online: true },
    ],
    funnel: false,
  },
  invites: [
    { id: 'inv-1', scope: 'guest', created: ago(120), expires: new Date(Date.now() + 6 * 86_400_000).toISOString() },
  ],
  devices: [
    { id: 'dev-phone', name: 'Pixel 8', scope: 'study', created: ago(10_000), last_seen: ago(15), last_ip: '192.168.1.44' },
    { id: 'dev-guest-1', name: 'iPhone d’Ana', scope: 'guest', learner: 'ana', created: ago(4_000), last_seen: ago(45), last_ip: '192.168.1.51' },
    { id: 'dev-read-1', name: 'Old tablet', scope: 'read', created: ago(20_000), last_seen: ago(5_000), last_ip: '192.168.1.57' },
  ],
}

export const guests: GuestInfo[] = [
  { learner: 'ana', devices: [remoteStatus.devices[1]], ai_used_today: 6, has_data: true },
  { learner: 'sam', devices: [], ai_used_today: 0, has_data: false },
]

// ---------------------------------------------------------------- .carrel packages

/** A package manifest, as the mock "reads" one from the file name. */
export function packageManifest(kind: PackageKind): Manifest {
  const lesson = '0001-data-at-scale'
  const files =
    kind === 'course'
      ? [
          'study/course.json',
          'study/mission.md',
          'study/syllabus.json',
          'study/glossary.json',
          'study/exam/bank.json',
          `study/lessons/${lesson}/lesson.json`,
          `study/lessons/${lesson}/lesson.fr.md`,
          `study/lessons/${lesson}/lesson.en.md`,
          'study/lessons/0002-two-phase-commit/lesson.json',
        ]
      : kind === 'lesson'
        ? [`study/lessons/${lesson}/lesson.json`, `study/lessons/${lesson}/lesson.fr.md`, 'share/syllabus-entry.json']
        : ['study/exam/bank.json', 'study/syllabus.json']
  return {
    format: 1,
    kind,
    carrel_version: '0.2.0',
    created: ago(90),
    course: {
      title: 'Gestion de données à grande échelle',
      short: 'GDGE',
      languages: ['fr', 'en'],
      primary_language: 'fr',
      mode: 'materials',
      color: '#1f7a8c',
      icon: 'database',
    },
    lesson: kind === 'lesson' ? lesson : undefined,
    files: files.map((path) => ({ path, sha256: '0'.repeat(64), size: 386 })),
    pdfs: [{ path: '1-Intro-2026bis.pdf', sha256: '1'.repeat(64), pages: 19 }],
  }
}

// Six weeks of runs: later weeks cache more and route to a smaller model, so
// cost and tokens per run fall steadily. Used by the mock /api/analytics.
export function analyticsEvents(): AnalyticsEvent[] {
  const cats = ['question', 'lesson', 'course', 'exam', 'digest']
  const tasks: Record<string, string> = {
    question: 'thread.answer', lesson: 'lesson.create', course: 'course.plan',
    exam: 'exam.grade', digest: 'materials.digest',
  }
  const out: AnalyticsEvent[] = []
  for (let d = 41; d >= 0; d--) {
    const week = Math.floor((41 - d) / 7)
    const model = ['claude-opus-4', 'claude-sonnet-4', 'claude-haiku-4'][Math.min(week, 2)]!
    for (let k = 0; k < 2 + (d % 3); k++) {
      const category = cats[(d * 3 + k) % cats.length]!
      const input = Math.round(78000 * (1 - week * 0.11) * (category === 'lesson' ? 1.35 : 1))
      const output = Math.round(input * (0.14 + (k % 3) * 0.015))
      const cacheRead = Math.round(input * (0.08 + week * 0.12))
      const total = input + output + cacheRead
      const at = ago(d * 1440 + (8 + k * 4) * 60)
      out.push({
        id: `an-${d}-${k}`, job_id: `job-an-${d}-${k}`, timestamp: at, started: at,
        finished: new Date(new Date(at).getTime() + 150000).toISOString(),
        task: tasks[category]!, category, status: 'done', course: courses[(d + k) % 2]!.id,
        lesson: category === 'lesson' || category === 'question' ? '0002-two-phase-commit' : undefined,
        provider: week < 3 ? 'claude' : 'opencode', model, tier: 'balanced',
        duration_ms: Math.round(510000 * (1 - week * 0.09) + k * 23000),
        llm_trips: 3 + k, turns: 2 + k, tool_calls: 6 + k * 2,
        input, output, cache_read: cacheRead, cache_write: Math.round(input * 0.09),
        cached_output: Math.round(output * 0.18), total_tokens: total,
        cost_usd: Math.round(total * 0.0000034 * (week ? 1 : 1.8) * 10000) / 10000, cost_estimated: true,
        diagrams_rendered: category === 'lesson' ? 3 : 0,
        diagrams_redrawn: category === 'lesson' ? (week < 3 ? 3 : 1) : 0,
        lessons_in_syllabus: category === 'course' ? 12 : 0,
      })
    }
  }
  return out
}

export const pendingPackages: PendingPackage[] = [
  {
    path: 'droit-numerique.carrel',
    name: 'droit-numerique.carrel',
    size: 184_320,
    kind: 'course',
    title: 'Droit du numérique',
    created: ago(240),
    carrel_version: '0.2.0',
  },
  {
    path: 'shared/0002-two-phase-commit.carrel',
    name: '0002-two-phase-commit.carrel',
    size: 24_600,
    kind: 'lesson',
    title: 'Gestion de données à grande échelle',
    lesson: '0002-two-phase-commit',
    created: ago(1_500),
    carrel_version: '0.2.0',
  },
  { path: 'notes.carrel', name: 'notes.carrel', size: 900, error: 'bad package: this file is not a zip' },
]
