// The landing page's behaviour. Butler is the app's own: same rig, same drawing.
import type { ButlerAct } from '../web/app/lib/butlerActs'
import { paintButler } from '../web/app/lib/rewards/butler/figure'
import { Manners } from '../web/app/lib/rewards/butler/manners'
import { Rig, stillFrame } from '../web/app/lib/rewards/butler/rig'
import { fineness, onZoom } from '../web/app/lib/rewards/butler/sharp'
import { size } from './size'
import type { Text } from './text/en'

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T
/** This page's language: build.ts writes it into the page. */
const text: Text['live'] = JSON.parse($('text').textContent!)
const calm = matchMedia('(prefers-reduced-motion: reduce)')
let pointer: { x: number; y: number } | undefined
addEventListener('pointermove', e => { pointer = { x: e.clientX, y: e.clientY } }, { passive: true })

class Butler {
  private rig = new Rig()
  private canvas: HTMLCanvasElement
  private context: CanvasRenderingContext2D
  private frame = 0
  private last = 0
  private seen = false
  private manners = new Manners()
  private doing: ButlerAct = 'idle'
  private until = 0

  constructor(private host: HTMLElement, private act = host.dataset.act as ButlerAct) {
    this.canvas = host.querySelector('canvas')!
    this.context = this.canvas.getContext('2d')!
    this.start(this.act)
    this.rig.enter()
    host.addEventListener('pointermove', e => this.manners.stroke(e.clientX, host.clientWidth, performance.now()), { passive: true })
    new IntersectionObserver(([entry]) => { this.seen = !!entry?.isIntersecting; this.wake() }).observe(host)
    new ResizeObserver(() => this.refit()).observe(host)
    onZoom(() => this.refit())
    document.addEventListener('visibilitychange', () => this.wake())
    calm.addEventListener('change', () => this.wake())
  }

  private next: ButlerAct = 'idle'

  /** Does `act`, then settles into `after` once `seconds` have passed. */
  play(act: ButlerAct, seconds = 0, after: ButlerAct = 'idle') {
    this.act = act
    this.manners.leave()
    this.start(act)
    this.until = seconds
    if (seconds) this.next = after
    this.wake()
  }

  /** Answers a click, then goes back to what he was doing. */
  poke() {
    if (this.act === 'greet') this.act = 'idle' // one bow is enough
    this.start(this.manners.poke(this.doing === 'sleep'))
    this.wake()
  }

  private start(act: ButlerAct) {
    this.doing = act
    this.rig.play(act)
  }

  /** Sets the canvas to the screen's resolution; true if that changed it. */
  private fit() {
    const size = fineness(this.host.clientWidth)
    if (!size || (size === this.canvas.width && size === this.canvas.height)) return false
    this.canvas.width = this.canvas.height = size
    return true
  }

  private refit() {
    if (this.fit()) this.wake()
  }

  private wake() {
    cancelAnimationFrame(this.frame)
    this.last = performance.now()
    this.draw(this.last)
  }

  private gaze() {
    if (!pointer) return undefined
    const box = this.host.getBoundingClientRect()
    const x = pointer.x - box.left - box.width / 2, y = pointer.y - box.top - box.height / 3
    const reach = Math.hypot(x, y) + box.width
    return { x: x / reach, y: y / reach }
  }

  private draw = (now: number) => {
    if (!this.seen || document.hidden) return
    this.fit() // not every change of screen or zoom is announced
    const size = this.canvas.width
    if (!size) return
    if (!calm.matches) {
      this.manners.settle(this.rig.elapsed, now)
      if (!this.manners.act && this.until && this.rig.elapsed > this.until) {
        this.act = this.next
        this.until = 0
      }
      const act = this.manners.act ?? this.act
      if (act !== this.doing) this.start(act)
      this.rig.advance(Math.min(.1, (now - this.last) / 1000), this.gaze())
      this.last = now
    }
    this.context.clearRect(0, 0, size, size)
    paintButler(this.context, size, 'full', calm.matches ? stillFrame(this.act) : this.rig.frame())
    if (calm.matches) return
    cancelAnimationFrame(this.frame)
    this.frame = requestAnimationFrame(this.draw)
  }
}

const [hero, marker, staff] = [...document.querySelectorAll<HTMLElement>('.butler')].map(host => {
  const butler = new Butler(host)
  host.addEventListener('click', () => butler.poke())
  return butler
}) as [Butler, Butler, Butler]

let line = 0
document.querySelector('.scene .butler')!.addEventListener('click', () => { $('bubble').textContent = text.lines[++line % text.lines.length]! })

// Try one
const quiz = $<HTMLFormElement>('quiz')
const VERDICTS: Record<string, [string[], ButlerAct]> = {
  'right guess': [text.rightGuess, 'cheer'],
  'right unsure': [text.rightUnsure, 'cheer'],
  'right sure': [text.rightSure, 'cheer'],
  'wrong guess': [text.wrongGuess, 'comfort'],
  'wrong unsure': [text.wrongUnsure, 'comfort'],
  'wrong sure': [text.wrongSure, 'comfort'],
}
const say = (...parts: [tag: 'b' | 'p', text: string][]) => $('verdict').replaceChildren(...parts.map(([tag, text]) => Object.assign(document.createElement(tag), { textContent: text })))
const clearMarks = () => quiz.querySelectorAll('label').forEach(label => label.classList.remove('right', 'wrong'))

quiz.addEventListener('change', () => { clearMarks(); marker.play('think', 4) })
quiz.addEventListener('submit', event => {
  event.preventDefault()
  const data = new FormData(quiz), answer = data.get('a'), sure = data.get('c')
  if (!answer || !sure) return say(['p', answer ? text.noConfidence : text.noAnswer])
  const right = answer === '2'
  const [[title, comment], act] = VERDICTS[`${right ? 'right' : 'wrong'} ${sure}`]!
  clearMarks()
  quiz.querySelector('[name=a][value="2"]')!.parentElement!.classList.add('right')
  if (!right) quiz.querySelector('[name=a]:checked')!.parentElement!.classList.add('wrong')
  say(['b', title!], ['p', comment!], ['p', text.why])
  marker.play(act, 5)
})

// Butler's jobs
$('jobs').addEventListener('click', event => {
  const job = (event.target as HTMLElement).closest<HTMLElement>('[data-job]')
  if (!job) return
  for (const other of $('jobs').children) other.setAttribute('aria-pressed', String(other === job))
  staff.play(job.dataset.job as ButlerAct)
})

// The film: plays by itself while it is on screen, and jumps to a chapter on request.
const film = $<HTMLVideoElement>('tour'), chapters = [...$('chapters').querySelectorAll('button')]
let left = false // the visitor paused it: do not start it again
new IntersectionObserver(([entry]) => {
  if (!entry?.isIntersecting) film.pause()
  else if (!calm.matches && !left) film.play().catch(() => {})
}, { threshold: .4 }).observe(film)
film.addEventListener('pause', () => { const box = film.getBoundingClientRect(); left = !film.ended && box.top < innerHeight * .6 && box.bottom > innerHeight * .4 })
film.addEventListener('play', () => { left = false })
film.addEventListener('timeupdate', () => {
  const now = chapters.findLast(c => Number(c.dataset.at) <= film.currentTime + .05)
  for (const c of chapters) c.toggleAttribute('aria-current', c === now)
})
for (const c of chapters) c.addEventListener('click', () => {
  film.currentTime = Number(c.dataset.at)
  film.play().catch(() => {})
  film.scrollIntoView({ block: 'nearest', behavior: calm.matches ? 'auto' : 'smooth' })
})

// Browsers only let a page start a video by itself when it is muted.
const sound = $('sound'), soundOn = sound.textContent
film.addEventListener('volumechange', () => {
  const on = !film.muted && film.volume > 0
  sound.setAttribute('aria-pressed', String(on))
  sound.textContent = on ? text.soundOff : soundOn
})
sound.addEventListener('click', () => {
  film.muted = !film.muted
  if (film.muted) return
  if (!film.volume) film.volume = 1
  if (film.ended) film.currentTime = 0
  film.play().catch(() => {})
  film.scrollIntoView({ block: 'nearest', behavior: calm.matches ? 'auto' : 'smooth' })
})

// The language menu. A choice made here outranks the browser's setting (see build.ts).
const menu = $<HTMLDetailsElement>('lang')
menu.addEventListener('click', event => {
  const link = (event.target as HTMLElement).closest('a')
  if (!link) return
  try { localStorage.setItem('language', link.hreflang) } catch { /* private window: the link still works */ }
  link.hash = location.hash
})
addEventListener('click', event => { if (!menu.contains(event.target as Node)) menu.open = false })
addEventListener('keydown', event => { if (event.key === 'Escape' && menu.open) { menu.open = false; menu.querySelector('summary')!.focus() } })

// Downloads: the page ships with working links; a newer release replaces them.
const megabytes = (bytes: number) => size(document.documentElement.lang, Math.round(bytes / 1e6))
const agent = navigator.userAgent
const phone = /Android|iPhone|iPad/.test(agent) || (/Macintosh/.test(agent) && navigator.maxTouchPoints > 1)
const system = phone ? '' : /Windows/.test(agent) ? 'windows' : /Macintosh/.test(agent) ? 'mac' : /Linux|X11/.test(agent) ? 'linux' : ''
const NAMES: Record<string, string> = { windows: 'Windows', mac: 'macOS', linux: 'Linux' }

function offer() {
  const card = document.querySelector<HTMLElement>(`[data-os="${system}"]`)
  if (!card) {
    if (phone) $('get-note').textContent = text.phone
    return
  }
  card.classList.add('mine')
  const link = card.querySelector<HTMLAnchorElement>('.button')!
  $<HTMLAnchorElement>('get').href = link.href
  $('get').textContent = text.downloadFor.replace('{system}', NAMES[system]!)
  $('get-note').textContent = text.downloadNote.replace('{size}', link.querySelector('small')!.textContent!) + (system === 'mac' ? ` ${text.macChip}` : '')
}
offer()

interface Release { tag_name: string; assets: { name: string; size: number; browser_download_url: string }[] }
fetch('https://api.github.com/repos/NinjaShadowBoy/carrel/releases/latest').then(r => r.ok ? r.json() : null).then((release: Release | null) => {
  if (!release) return
  for (const link of document.querySelectorAll<HTMLAnchorElement>('[data-asset]')) {
    const asset = release.assets.find(a => a.name.endsWith(link.dataset.asset!))
    if (!asset?.browser_download_url.startsWith('https://github.com/NinjaShadowBoy/carrel/')) continue
    link.href = asset.browser_download_url
    const size = link.querySelector('small')
    if (size) size.textContent = megabytes(asset.size)
  }
  $('version').textContent = release.tag_name.replace(/^v/, '')
  offer()
}).catch(() => {}) // offline or rate-limited: the built-in links still work
