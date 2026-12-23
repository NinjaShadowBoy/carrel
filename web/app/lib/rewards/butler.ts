export type Mood = 'ready' | 'thinking' | 'retry' | 'success' | 'complete'
export interface Pose { look: number; pitch: number; raise: number; leftRaise: number; ponder: number; tilt: number; grin: number }

const clamp = (x: number) => Math.min(1, Math.max(0, x))
const pulse = (x: number) => Math.sin(Math.PI * clamp(x)) ** 2

// The coat dips before liftoff and on landing while the feet stay planted.
export function jump(t: number) {
  const phase = clamp((t - .16) / .42)
  return {
    height: 13 * 4 * phase * (1 - phase),
    bend: 7 * pulse(t / .16) + 5 * pulse((t - .58) / .21),
  }
}

export function paintButler(c: CanvasRenderingContext2D, p: Pose, mood: Mood, t: number, still: boolean) {
  const white = '#fffcf6', ink = '#232235', hair = '#422c2a'
  const { sin, cos } = Math
  const happy = mood === 'success' || mood === 'complete'
  const { height, bend } = happy && !still ? jump(t) : { height: 0, bend: 0 }
  const breath = still ? 0 : sin(t * 2.25)
  const wave = still || mood !== 'ready' ? 0 : pulse(t / 1.55)
  const nod = !still && mood === 'retry' ? pulse(t / .62) : 0
  const blink = still ? 0 : pulse((t - 1.37) / .16) + pulse(((t % 4.77) - 3.92) / .17)
  const lift = height - bend + breath * 1.4
  const roll = p.tilt + p.look * .065 + wave * .07 - height * .006
  c.lineCap = c.lineJoin = 'round'
  function gradient(y: number, h: number, a: string, b: string) {
    const g = c.createLinearGradient(0, y, 0, y + h)
    g.addColorStop(0, a)
    g.addColorStop(1, b)
    return g
  }
  type Paint = string | CanvasGradient
  function draw(fill: Paint, stroke = '', width = 2) {
    if (fill) { c.fillStyle = fill; c.fill() }
    if (stroke) { c.strokeStyle = stroke; c.lineWidth = width; c.stroke() }
  }
  function oval(x: number, y: number, rx: number, ry: number, color: Paint, edge = '', w = 2) {
    c.beginPath()
    c.ellipse(x, y, rx, ry, 0, 0, 2 * Math.PI)
    draw(color, edge, w)
  }
  function box(x: number, y: number, w: number, h: number, r: number, color: Paint, edge = '') {
    c.beginPath()
    c.roundRect(x, y, w, h, r)
    draw(color, edge)
  }
  function curve(x: number, y: number, u: number, v: number, a: number, b: number, color: Paint, w: number) {
    c.beginPath()
    c.moveTo(x, y)
    c.quadraticCurveTo(u, v, a, b)
    c.lineWidth = w
    c.strokeStyle = color
    c.stroke()
  }
  function mirror(fn: (side: number) => void) {
    for (const side of [-1, 1]) {
      c.save()
      c.scale(side, 1)
      fn(side)
      c.restore()
    }
  }

  c.save()
  c.translate(80, 0)
  oval(0, 146, 36 - height * .48, 4, '#251e3938')
  mirror(side => {
    const air = height / 13
    const floor = 146 - height + air * (1.2 + side * .9)
    c.translate(15 + air * 1.5, floor)
    c.rotate(air * (.15 + side * .06))
    c.beginPath()
    c.moveTo(-9, -4)
    c.bezierCurveTo(-10, -16, 3, -17, 10, -10)
    c.bezierCurveTo(16, -3, 12, 0, 7, 0)
    c.lineTo(-4, 0)
    c.quadraticCurveTo(-9, 0, -9, -4)
    draw(gradient(-14, 14, '#525675', ink), ink)
    curve(2, -10, 5, -10, 7, -8, '#969bb6', 1.8)
  })
  c.translate(0, -lift)
  function arm(side: number) {
    const right = side > 0
    const raised = right ? Math.max(wave, p.raise) : p.leftRaise
    const thinking = right ? p.ponder : 0
    const wag = right ? sin(13 * t) * wave : 0
    // Relax the wrists downward. Swing out to wave, or inward to the chin.
    const x = 40 + raised * 23 + 4 * sin(Math.PI * raised) - thinking * 19 + wag
    const y = 116 - raised * 33 - thinking * 12 - bend * .55 + breath * .45
    const angle = Math.PI + .12 - raised * 3.13 + thinking * 2.25 + wag * .2
    return { x, y, angle, raised, thinking }
  }

  function sleeve(path: () => void) {
    c.beginPath()
    path()
    draw('', ink, 14)
    draw('', '#424862', 10)
  }

  // The sleeve starts under the lapel. The jacket masks the shoulder seam.
  mirror(side => {
    const { x, y, angle, thinking, raised } = arm(side)
    const reach = 12 + raised * 5 + thinking * 6
    sleeve(() => {
      c.moveTo(22, 98)
      c.bezierCurveTo(39 + raised * 11, 100 + raised * 12,
        x - reach * sin(angle) + thinking * 13, y + reach * cos(angle), x, y)
    })
  })

  // Tailcoat, satin lapels and shirt.
  box(-34, 79, 68, 51, 15, gradient(88, 42, '#505371', ink), ink)
  mirror(() => {
    c.beginPath()
    c.moveTo(0, 119); c.lineTo(27, 93); c.lineTo(0, 86)
    draw('#666c89')
    c.beginPath()
    c.moveTo(0, 118); c.lineTo(14, 89); c.lineTo(0, 88)
    draw(white)
  })
  oval(0, 112, 2, 2, ink)
  oval(0, 123, 2, 2, '#ffc35d')
  curve(-25, 112, -21, 105, -16, 112, '#ff6a68', 3)
  curve(-26, 113, -22, 114, -15, 113, '#8a8fab', 2)

  c.save()
  c.translate(0, 90 + nod * 4)
  c.rotate(roll)
  c.translate(0, -90 + bend * .3 - breath)
  const skin = gradient(38, 55, '#ffe4ba', '#f4aa79')
  mirror(() => {
    oval(44, 71, 9, 10, skin, hair)
    oval(46, 71, 4, 5, '#dc855d')
  })
  box(-45, 28, 90, 68, 20, skin, hair)
  c.beginPath()
  c.moveTo(-44, 66)
  c.bezierCurveTo(-55, 33, -34, 23, -19, 24)
  c.bezierCurveTo(5, 23, 3, 10, 26, 23)
  c.bezierCurveTo(45, 25, 51, 42, 44, 66)
  c.lineTo(36, 61)
  c.quadraticCurveTo(37, 45, 21, 41)
  c.quadraticCurveTo(8, 52, -24, 43)
  c.quadraticCurveTo(-36, 45, -36, 61)
  c.closePath()
  draw(gradient(18, 30, '#784338', hair), hair)
  curve(-22, 33, 3, 33, 9, 25, '#9e6150', 3.4)
  mirror(() => curve(41, 54, 42, 65, 40, 65, '#bda79b', 8))

  c.translate(p.look * 4, p.pitch * 3 + nod * 3)
  mirror(side => {
    oval(27, 77, 7, 3.8, '#eb826f')
    curve(12, 52, 18, 48 - 5 * p.grin, 25, 51 + p.tilt * side * 17, hair, 3)
    const closed = Math.max(blink, p.grin)
    if (closed > .86) curve(11, 66, 18, 55, 25, 66, ink, 4)
    else {
      c.translate(18, 64)
      c.scale(1, 1 - closed)
      oval(0, 0, 9, 10, white)
      const x = p.look * side * 2.6
      oval(x, p.pitch * 2, 6.7, 8.6, ink)
      oval(x - side * 2.1, p.pitch * 2 - 3.4, 2.3, 2.3, white)
    }
  })
  oval(0, 85, 7, 2.8 + p.grin * 4, '#872d38')
  oval(0, 86 + p.grin * 2, 4, 1.5 + p.grin, '#fb8285')
  mirror(() => {
    c.translate(0, 79)
    c.rotate(-.08 * breath - .18 * p.grin + .018 * bend)
    c.beginPath()
    c.moveTo(-1, -3)
    c.bezierCurveTo(7, -9, 17, 6, 24, -2)
    c.bezierCurveTo(24, 9, 11, 10, -1, 3)
    draw(hair)
  })
  oval(0, 73, 7, 5.5, '#eb9166')
  oval(-2, 71, 3, 1.5, '#ffca95')
  curve(30, 71, 42 - roll * 12, 98, 21, 107, '#a66d21', 3)
  curve(30, 71, 42 - roll * 12, 98, 21, 107, '#ffd269', 1.5)
  oval(18, 64, 13, 13, '#d4f7ff26', '#8e5218', 4.5)
  oval(18, 64, 13, 13, '', '#ffda73', 2.8)
  curve(10, 59, 11, 57, 14, 56, white, 2)
  c.restore()

  c.save()
  c.translate(0, 99 + nod * 3)
  c.rotate(roll * .65)
  mirror(() => {
    c.beginPath()
    c.moveTo(0, 1); c.lineTo(11, -6); c.quadraticCurveTo(19, -10, 16, 5)
    c.quadraticCurveTo(15, 11, 0, 2)
    draw(gradient(-7, 12, '#ff645f', '#b42140'), '#82243c')
  })
  box(-4, -4, 8, 10, 3, '#fc474f', '#91203b')
  c.restore()

  mirror(side => {
    const { x, y, angle, raised, thinking } = arm(side)
    // Only the forearm crosses the jacket when he rests a hand at his chin.
    if (thinking > 0) {
      sleeve(() => {
        c.moveTo(x + 16 * thinking, y + 10 * thinking)
        c.quadraticCurveTo(x + 13 * thinking, y + 14 * thinking, x, y)
      })
    }
    c.translate(x, y)
    c.rotate(angle)

    // A tucked thumb at rest opens toward the face when the palm turns up.
    const tucked = clamp(1 - 2 * raised - thinking)
    const open = clamp(2 * raised - 1)
    const tip = -16 - raised * 4
    c.beginPath()
    c.moveTo(-5, 1)
    c.bezierCurveTo(-8, -3, -8 - open * 7, -9, -7 - open * 4, -12)
    if (open > 0) c.quadraticCurveTo(-7 - open * 2, -12 - open * 3, -7, -12 + open)
    c.bezierCurveTo(-7, tip + 1, -4, tip, 0, tip)
    c.bezierCurveTo(6, tip, 8, -12, 8 - tucked, -9)
    const thumb = 2.8 * tucked
    c.bezierCurveTo(8 + thumb, -8, 8 + thumb, -5, 5, 1)
    c.closePath()
    draw(gradient(tip, -tip, white, '#e1e6f4'), ink)
    if (raised > 0) {
      c.globalAlpha = raised
      for (const finger of [-2, 3]) {
        curve(finger, tip + 1, finger, tip + 2, finger, tip + 5, '#c5c6db', 1.4)
      }
    }
  })
  c.restore()
  if (happy) mirrorStars(c, t, still)
}

function mirrorStars(c: CanvasRenderingContext2D, t: number, still: boolean) {
  for (let i = 0; i < 6; i++) {
    const rise = still ? .65 : clamp((t - .18 - .045 * i) / .84)
    const r = 9 * pulse(rise)
    if (r < .1) continue
    c.save()
    c.translate(80 + (i % 2 ? 1 : -1) * (37 + i * 4 + rise * 12), 40 + i * 9 - rise * 34)
    c.rotate(rise * 1.8)
    c.beginPath()
    for (let j = 0; j < 4; j++) {
      c.lineTo(0, -r)
      c.quadraticCurveTo(.8, -.8, r, 0)
      c.rotate(Math.PI / 2)
    }
    c.fillStyle = i % 3 ? '#ffcf58' : '#f68766'
    c.fill()
    c.restore()
  }
}
