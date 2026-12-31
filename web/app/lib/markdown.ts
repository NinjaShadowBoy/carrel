// Carrel Markdown (docs/formats.md): GFM + KaTeX + alerts + source: links +
// ```diagram, ```quiz and ```anatomy fenced JSON blocks, and ```alera diagrams.
//
// Rendering returns HTML with placeholders for the interactive blocks
// (<div data-carrel-block="quiz|diagram|alera|anatomy" data-index="N">) plus the parsed
// blocks, which CarrelMarkdown.vue mounts as Vue components.
import markdownit from 'markdown-it'
import type { MarkdownIt, Token } from 'markdown-it'
import DOMPurify from 'dompurify'
import { mathReady, loadMath, loadedPlugin, needsMath } from './mathAssets'
import { courseFileUrl, lessonAssetUrl } from '../api/client'
import { validChallenge } from '../components/lesson/quiz'
import { readAnatomy, type AnatomyModel } from './anatomy/model'
import type { DiagramBlock, QuizBlock } from '../api/types'

export type AlertType = 'note' | 'tip' | 'warning' | 'exam' | 'source' | 'important' | 'caution'
const ALERT_RE = /^\[!(NOTE|TIP|WARNING|EXAM|SOURCE|IMPORTANT|CAUTION)\][ \t]*/i

export type ParsedBlock =
  | { type: 'alera'; data: { source: string } }
  | { type: 'anatomy'; data: AnatomyModel }
  | { type: 'quiz'; data: QuizBlock }
  | { type: 'diagram'; data: DiagramBlock }
  | { type: 'error'; kind: string; message: string; raw: string }

/** A top-level section of a lesson (one `##` heading). */
export interface TocEntry {
  id: string
  index: number
  title: string
}

export interface RenderEnv {
  /** Static, non-navigable content, also safe in a choice button or exam. */
  question?: boolean
  course: string
  lesson?: string
  alertLabel: (t: AlertType) => string
  /** aria-label of a code block's copy button */
  copyLabel?: string
  /** label of the bottom-of-section collapse button */
  collapseSectionLabel?: string
  blocks: ParsedBlock[]
  /** id prefix: when set, `##` sections become collapsible <details>. */
  sections?: string
  toc: TocEntry[]
}

type MdEnv = Parameters<MarkdownIt['render']>[1]

function escapeHtml(s: string) {
  return s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!)
}

function alertsPlugin(md: MarkdownIt) {
  md.core.ruler.after('inline', 'carrel_alerts', (state) => {
    const tokens = state.tokens
    for (let i = 0; i < tokens.length; i++) {
      if (tokens[i].type !== 'blockquote_open') continue
      const para = tokens[i + 1]
      const inline = tokens[i + 2]
      if (para?.type !== 'paragraph_open' || inline?.type !== 'inline') continue
      const m = ALERT_RE.exec(inline.content)
      if (!m) continue
      const type = m[1].toLowerCase() as AlertType
      // find the matching close at the same nesting level
      let depth = 0
      let close = -1
      for (let j = i; j < tokens.length; j++) {
        if (tokens[j].type === 'blockquote_open') depth++
        if (tokens[j].type === 'blockquote_close' && --depth === 0) {
          close = j
          break
        }
      }
      if (close < 0) continue
      tokens[i].tag = 'aside'
      tokens[i].attrSet('class', `alert alert-${type}`)
      tokens[i].attrSet('data-alert', type)
      tokens[close].tag = 'aside'
      // strip the marker from the first text child
      inline.content = inline.content.slice(m[0].length)
      const kids = inline.children ?? []
      if (kids[0]?.type === 'text') {
        kids[0].content = kids[0].content.replace(ALERT_RE, '')
        if (!kids[0].content && (kids[1]?.type === 'softbreak' || kids[1]?.type === 'hardbreak')) kids.splice(0, 2)
        else if (!kids[0].content) kids.splice(0, 1)
      }
      // an empty first paragraph (marker alone on its line) is dropped
      const title = new state.Token('carrel_alert_title', '', 0)
      title.meta = { type }
      tokens.splice(i + 1, 0, title)
      if (!inline.content.trim() && kids.length === 0) {
        tokens.splice(i + 2, 3) // paragraph_open, inline, paragraph_close
      }
    }
  })
  md.renderer.rules.carrel_alert_title = (tokens, idx, _o, envIn) => {
    const env = envIn as unknown as RenderEnv
    const type = (tokens[idx].meta as { type: AlertType }).type
    return `<p class="alert-title"><span class="alert-glyph" aria-hidden="true"></span>${escapeHtml(env.alertLabel(type))}</p>\n`
  }
}

const FOLD_UP_ICON =
  '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m18 15-6-6-6 6"/></svg>'

// Wraps each top-level `##` section in <details open> so the reader can fold
// it. Native <details> needs no script, and find-in-page opens a folded one.
function sectionsPlugin(md: MarkdownIt) {
  md.core.ruler.push('carrel_sections', (state) => {
    const env = state.env as unknown as RenderEnv
    if (!env.sections) return
    const html = (content: string) => {
      const t = new state.Token('html_block', '', 0)
      t.content = content
      return t
    }
    const closeSection = (secIndex: number) => {
      const label = escapeHtml(env.collapseSectionLabel || 'Collapse section')
      return html(
        `<div class="lsec-foot no-anchor noprint"><button type="button" class="lsec-fold" data-fold-sec="${secIndex}">${FOLD_UP_ICON}<span>${label}</span></button></div></div></details>\n`,
      )
    }
    const src = state.tokens
    const out: Token[] = []
    let openIndex = -1
    for (let i = 0; i < src.length; i++) {
      const t = src[i]
      if (t.type === 'heading_open' && t.tag === 'h2' && t.level === 0 && src[i + 1]?.type === 'inline') {
        const index = env.toc.length
        const id = `${env.sections}-s${index}`
        const title = src[i + 1].content.replace(/[*_`$]/g, '').trim()
        env.toc.push({ id, index, title })
        t.attrSet('id', id)
        if (openIndex >= 0) out.push(closeSection(openIndex))
        out.push(html(`<details class="lsec" open data-sec="${index}"><summary class="lsec-head">`))
        out.push(t, src[i + 1], src[i + 2])
        out.push(html('</summary><div class="lsec-body">\n'))
        openIndex = index
        i += 2
        continue
      }
      out.push(t)
    }
    if (openIndex >= 0) out.push(closeSection(openIndex))
    state.tokens = out
  })
}

function linkRules(md: MarkdownIt) {
  const defaultLink =
    md.renderer.rules.link_open ?? ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options))
  md.renderer.rules.link_open = (tokens, idx, options, envIn, self) => {
    const env = envIn as unknown as RenderEnv
    const tok = tokens[idx]
    const href = String(tok.attrGet('href') ?? '')
    if (href.startsWith('source:')) {
      let path = href.slice('source:'.length)
      try {
        path = decodeURI(path)
      } catch {
        /* keep raw */
      }
      tok.attrSet('href', courseFileUrl(env.course, path))
      tok.attrSet('target', '_blank')
      tok.attrSet('rel', 'noopener')
      tok.attrSet('class', 'source-link')
      tok.attrSet('data-source', path)
    } else if (/^https?:/i.test(href)) {
      tok.attrSet('target', '_blank')
      tok.attrSet('rel', 'noopener noreferrer')
      tok.attrSet('class', 'ext-link')
    }
    return defaultLink(tokens, idx, options, envIn, self)
  }
  md.validateLink = (url: string) => !/^(javascript|vbscript|file|data):/i.test(url.trim())

  const defaultImage = md.renderer.rules.image!
  md.renderer.rules.image = (tokens, idx, options, envIn, self) => {
    const env = envIn as unknown as RenderEnv
    const tok = tokens[idx]
    const src = String(tok.attrGet('src') ?? '')
    if (src.startsWith('source:')) tok.attrSet('src', courseFileUrl(env.course, src.slice(7)))
    else if (env.lesson && !/^([a-z]+:|\/)/i.test(src)) tok.attrSet('src', lessonAssetUrl(env.course, env.lesson, src))
    tok.attrSet('loading', 'lazy')
    return defaultImage(tokens, idx, options, envIn, self)
  }

  md.renderer.rules.table_open = () => '<div class="table-wrap"><table>\n'
  md.renderer.rules.table_close = () => '</table></div>\n'
}

// Code block: visual port of Beautiful UI's CodeBlock (MIT, beautifului.dev):
// a header with the language and a copy button, numbered lines, light
// syntax colors. Numbers and the language are CSS-generated (counter,
// attr()) and the button holds only icons, so the block's text is the code
// alone: highlights anchored in code keep matching. CarrelMarkdown handles
// the copy click.
const MATH_FENCES = new Set(['math'])
const PLAIN = new Set(['', 'text', 'txt', 'plain', 'plaintext', 'output', 'console', 'log'])
const KEYWORDS = new Set(
  (
    'import from export default async function const let var await return if else elif for while do end new throw try catch ' +
    'finally null nil none true false undefined class interface extends implements public private protected static final void ' +
    'int long double float char boolean bool string struct enum switch case break continue def defmodule defp fn when with ' +
    'cond receive spawn send in is not and or lambda yield pass raise package go func'
  ).split(' '),
)
// SQL words are common identifiers elsewhere: colored in SQL, or when written in capitals
const SQL_KEYWORDS = new Set(
  (
    'select from where join left right inner outer group by order having insert into values update set delete create ' +
    'drop alter table view index primary key foreign references begin commit rollback transaction as on distinct limit ' +
    'union all exists between like and or not null is in case when then else end count sum avg min max'
  ).split(' '),
)
const LINE_COMMENT: Record<string, string> = {
  py: '#', python: '#', sh: '#', bash: '#', shell: '#', zsh: '#', elixir: '#', ex: '#', exs: '#', rb: '#', ruby: '#',
  yaml: '#', yml: '#', make: '#', makefile: '#', toml: '#', r: '#', perl: '#',
  sql: '--', plsql: '--', haskell: '--', hs: '--', lua: '--', ada: '--',
  tex: '%', latex: '%', erlang: '%', erl: '%', prolog: '%', matlab: '%',
}
const TOKEN = /("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`[^`]*`|\/\*.*?\*\/|\b\d+(?:\.\d+)?\b|[A-Za-z_$][\w$]*(?=\s*\()|[A-Za-z_]\w*)/g

function highlightLine(line: string, lang: string): string {
  if (PLAIN.has(lang)) return escapeHtml(line)
  const lc = LINE_COMMENT[lang] ?? '//'
  let out = ''
  let last = 0
  let cut = line.length
  // a line comment ends the colored part (outside strings, roughly)
  const ci = indexOutsideStrings(line, lc)
  if (ci >= 0) cut = ci
  const code = line.slice(0, cut)
  for (const m of code.matchAll(TOKEN)) {
    const i = m.index ?? 0
    const tok = m[0]
    let cls = ''
    if (/^["'`]/.test(tok) || /^\d/.test(tok)) cls = 'tk-str'
    else if (tok.startsWith('/*')) cls = 'tk-com'
    else if (KEYWORDS.has(tok) || (SQL_KEYWORDS.has(tok.toLowerCase()) && (lang === 'sql' || lang === 'plsql' || /^[A-Z]{2,}$/.test(tok)))) cls = 'tk-key'
    else if (/^[A-Za-z_$][\w$]*$/.test(tok) && /^\s*\(/.test(code.slice(i + tok.length))) cls = 'tk-fn'
    if (!cls) continue
    out += escapeHtml(code.slice(last, i)) + `<span class="${cls}">${escapeHtml(tok)}</span>`
    last = i + tok.length
  }
  out += escapeHtml(code.slice(last))
  if (cut < line.length) out += `<span class="tk-com">${escapeHtml(line.slice(cut))}</span>`
  return out
}

/** Index of a line comment marker that is not inside a string, or -1. */
function indexOutsideStrings(line: string, marker: string): number {
  let q = ''
  for (let i = 0; i < line.length; i++) {
    const c = line[i]
    if (q) {
      if (c === '\\') i++
      else if (c === q) q = ''
    } else if (c === '"' || c === "'" || c === '`') q = c
    else if (line.startsWith(marker, i) && (marker !== '#' || i === 0 || /\s/.test(line[i - 1]))) return i
  }
  return -1
}

const COPY_ICON =
  '<svg class="cb-i-copy" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="9" width="12" height="12" rx="2.5"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>' +
  '<svg class="cb-i-done" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6L9 17l-5-5"/></svg>'

function codeBlock(content: string, info: string, copyLabel: string): string {
  const lang = info.toLowerCase()
  const lines = content.replace(/\n$/, '').split('\n')
  const body = lines.map((l) => `<span class="cb-line">${highlightLine(l, lang)}</span>`).join('\n')
  return (
    `<div class="code-block">` +
    `<div class="cb-head"><span class="cb-lang" data-lang="${escapeHtml(info || 'code')}" aria-hidden="true"></span>` +
    `<button type="button" class="cb-copy" data-copy-code aria-label="${escapeHtml(copyLabel)}">${COPY_ICON}</button></div>` +
    `<pre><code${lang ? ` class="language-${escapeHtml(lang)}"` : ''}>${body}\n</code></pre></div>\n`
  )
}

function fenceRules(md: MarkdownIt) {
  const defaultFence = md.renderer.rules.fence!
  md.renderer.rules.fence = (tokens, idx, options, envIn, self) => {
    const env = envIn as unknown as RenderEnv
    const tok: Token = tokens[idx]
    const info = tok.info.trim().split(/\s+/)[0]
    if (MATH_FENCES.has(info)) return defaultFence(tokens, idx, options, envIn, self)
    if (env.question || !['quiz', 'diagram', 'alera', 'anatomy'].includes(info)) return codeBlock(tok.content, info, env.copyLabel ?? 'Copy')
    let block: ParsedBlock
    try {
      // An alera block is diagram text, the others are JSON.
      const data = info === 'alera' ? { source: tok.content } : JSON.parse(tok.content)
      if (info === 'alera') {
        if (!tok.content.trim()) throw new Error('alera needs a PlantUML or Mermaid diagram')
        block = { type: 'alera', data }
      } else if (info === 'anatomy') {
        block = { type: 'anatomy', data: readAnatomy(data) }
      } else if (info === 'quiz') {
        if (!data || typeof data.id !== 'string' || typeof data.prompt !== 'string') throw new Error('quiz needs id and prompt')
        if (['order', 'match', 'estimate'].includes(data.format) && !validChallenge(data)) {
          throw new Error('Invalid quiz options, range or key')
        }
        block = { type: 'quiz', data }
      } else {
        if (!data || typeof data.src !== 'string') throw new Error('diagram needs src')
        block = { type: 'diagram', data }
      }
    } catch (e) {
      block = { type: 'error', kind: info, message: e instanceof Error ? e.message : String(e), raw: tok.content }
    }
    const n = env.blocks.push(block) - 1
    return `<div class="carrel-block carrel-${block.type}" data-carrel-block="${block.type}" data-index="${n}"></div>\n`
  }
}

type Plugin = typeof import('./mathEngine')['plugin']
let katexPlugin: Plugin | null = null
let mathStarting = false

function build(): MarkdownIt {
  const m = markdownit({ html: false, linkify: true, typographer: true, breaks: false })
  // KaTeX is installed in its original position once the lazy load finishes.
  if (katexPlugin) m.use(katexPlugin, { throwOnError: false, enableFencedBlocks: true })
  alertsPlugin(m)
  linkRules(m)
  fenceRules(m)
  sectionsPlugin(m)
  return m
}

let instance: MarkdownIt | null = null
function md(): MarkdownIt {
  if (!instance) instance = build()
  return instance
}

function startMath(source: string): void {
  // Always read mathReady.value before short-circuiting so every concurrent
  // computed/render re-runs once KaTeX finishes loading.
  void mathReady.value
  if (!katexPlugin) {
    const readyPlugin = loadedPlugin()
    if (readyPlugin) {
      katexPlugin = readyPlugin
      instance = null
      return
    }
  }
  if (katexPlugin || !needsMath(source) || mathStarting) return
  mathStarting = true
  void loadMath()
    .then(({ plugin }) => {
      katexPlugin = plugin
      instance = null // rebuild so the plugin keeps its original rule order
      mathReady.value = true
    })
    .catch(() => {
      mathStarting = false
    })
}

const PURIFY = {
  ADD_ATTR: ['target', 'rel', 'data-carrel-block', 'data-index', 'data-alert', 'data-source', 'aria-hidden', 'open', 'data-sec', 'data-fold-sec'],
  ADD_TAGS: ['semantics', 'annotation', 'details', 'summary'],
}

export function renderCarrel(
  source: string,
  ctx: { question?: boolean; allowSources?: boolean; course: string; lesson?: string; alertLabel: (t: AlertType) => string; copyLabel?: string; collapseSectionLabel?: string; sections?: string },
): { html: string; blocks: ParsedBlock[]; toc: TocEntry[] } {
  startMath(source ?? '')
  const env: RenderEnv = { ...ctx, blocks: [], toc: [] }
  const raw = md().render(source ?? '', env as unknown as MdEnv)
  // No nested buttons, external requests or links to study materials in an exam.
  const html = DOMPurify.sanitize(raw, ctx.question
    ? { ...PURIFY, FORBID_TAGS: ctx.allowSources ? ['button', 'img'] : ['button', 'a', 'img'] }
    : PURIFY) as string
  return { html, blocks: env.blocks, toc: env.toc }
}

/** Inline-only rendering for short texts (quiz prompts, options, glossary). */
export function renderInline(source: string, course = '', links = true): string {
  startMath(source ?? '')
  const env: RenderEnv = { course, alertLabel: () => '', blocks: [], toc: [] }
  return DOMPurify.sanitize(md().renderInline(source ?? '', env as unknown as MdEnv), { ...PURIFY, FORBID_TAGS: links ? ['img'] : ['a', 'img'] }) as string
}
