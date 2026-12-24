// The landing page's behaviour. Butler is the app's own: same rig, same drawing.
import type { ButlerAct } from '../web/app/lib/butlerActs'
import { paintButler } from '../web/app/lib/rewards/butler/figure'
import { Manners } from '../web/app/lib/rewards/butler/manners'
import { Rig, stillFrame } from '../web/app/lib/rewards/butler/rig'

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T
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
    new ResizeObserver(() => this.fit()).observe(host)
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

  private fit() {
    const size = Math.round(this.host.clientWidth * Math.min(2.500, devicePixelRatio || 1))
    if (!size || (size === this.canvas.width && size === this.canvas.height)) return
    this.canvas.width = this.canvas.height = size
    this.wake()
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
    const size = this.canvas.width
    if (!size || !this.seen || document.hidden) return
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

const LINES = ['Good evening. Which exam is it?', 'Your notes are sorted. I had a free minute.', 'I can’t sit it for you. I did ask.', 'Tea first, then question one.']
let line = 0
document.querySelector('.scene .butler')!.addEventListener('click', () => { $('bubble').textContent = LINES[++line % LINES.length]! })

// Try one
const quiz = $<HTMLFormElement>('quiz')
const VERDICTS: Record<string, [string, string, ButlerAct]> = {
  'right guess': ['Right, and you called it a guess.', 'You knew more than you gave yourself credit for. Carrel would write that down.', 'cheer'],
  'right unsure': ['Right. You can trust that one a bit more.', 'Carrel would ask it again in a few days, worded differently, to make sure.', 'cheer'],
  'right sure': ['Right, and you knew it.', 'Then I won’t bother you with this one for a while.', 'cheer'],
  'wrong guess': ['Not this time, but you knew you were guessing.', 'That’s an accurate view of yourself, which is worth something. Now learn the reason.', 'comfort'],
  'wrong unsure': ['Not quite. You were right to hesitate.', 'Carrel would teach it again, then ask you once more tomorrow.', 'comfort'],
  'wrong sure': ['Wrong, and you were sure.', 'Those are the useful ones to find before the exam does. Carrel would bring it back first.', 'comfort'],
}
const WHY = 'Out of 1,000 people, about 1 is sick and tests positive, but about 50 healthy people do too. So a positive result means roughly 1 chance in 51.'
const say = (...parts: [tag: 'b' | 'p', text: string][]) => $('verdict').replaceChildren(...parts.map(([tag, text]) => Object.assign(document.createElement(tag), { textContent: text })))
const clearMarks = () => quiz.querySelectorAll('label').forEach(label => label.classList.remove('right', 'wrong'))

quiz.addEventListener('change', () => { clearMarks(); marker.play('think', 4) })
quiz.addEventListener('submit', event => {
  event.preventDefault()
  const data = new FormData(quiz), answer = data.get('a'), sure = data.get('c')
  if (!answer || !sure) return say(['p', answer ? 'And how sure are you? That part counts.' : 'You haven’t answered yet.'])
  const right = answer === '2'
  const [title, comment, act] = VERDICTS[`${right ? 'right' : 'wrong'} ${sure}`]!
  clearMarks()
  quiz.querySelector('[name=a][value="2"]')!.parentElement!.classList.add('right')
  if (!right) quiz.querySelector('[name=a]:checked')!.parentElement!.classList.add('wrong')
  say(['b', title], ['p', comment], ['p', WHY])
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
const sound = $('sound')
film.addEventListener('volumechange', () => {
  const on = !film.muted && film.volume > 0
  sound.setAttribute('aria-pressed', String(on))
  sound.textContent = on ? 'Turn the music off' : 'Turn the music on'
})
sound.addEventListener('click', () => {
  film.muted = !film.muted
  if (film.muted) return
  if (!film.volume) film.volume = 1
  if (film.ended) film.currentTime = 0
  film.play().catch(() => {})
  film.scrollIntoView({ block: 'nearest', behavior: calm.matches ? 'auto' : 'smooth' })
})

// Downloads: the page ships with working links; a newer release replaces them.
const megabytes = (bytes: number) => `${Math.round(bytes / 1e6)} MB`
const agent = navigator.userAgent
const phone = /Android|iPhone|iPad/.test(agent) || (/Macintosh/.test(agent) && navigator.maxTouchPoints > 1)
const system = phone ? '' : /Windows/.test(agent) ? 'windows' : /Macintosh/.test(agent) ? 'mac' : /Linux|X11/.test(agent) ? 'linux' : ''
const NAMES: Record<string, string> = { windows: 'Windows', mac: 'macOS', linux: 'Linux' }

function offer() {
  const card = document.querySelector<HTMLElement>(`[data-os="${system}"]`)
  if (!card) {
    if (phone) $('get-note').textContent = 'Carrel runs on a computer: Windows, Linux or macOS. You can then pair your phone with it.'
    return
  }
  card.classList.add('mine')
  const link = card.querySelector<HTMLAnchorElement>('.button')!
  $<HTMLAnchorElement>('get').href = link.href
  $('get').textContent = `Download for ${NAMES[system]}`
  $('get-note').textContent = `Free, ${link.querySelector('small')!.textContent}, no account.${system === 'mac' ? ' For Macs with Apple silicon.' : ''}`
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
    if (link.dataset.asset === '_aarch64.dmg') $('mac-note').textContent = 'It isn’t notarised, so macOS will ask you to allow it in Privacy & Security.'
  }
  $('version').textContent = release.tag_name.replace(/^v/, '')
  offer()
}).catch(() => {}) // offline or rate-limited: the built-in links still work
