// Flat shapes: one fill each, no outlines and no gradients.
export const INK = '#2a2740'
export const COLORS = {
  ink: INK, stripe: '#3a3659', paw: '#544e80', pawDark: '#353056', lid: '#47426c', fur: '#a19dbd', furDark: '#827ea3', furLight: '#c9c5de',
  face: '#fff4e2', muzzle: '#ffffff', blush: '#ff9f93', pad: '#f7a9a8',
  coat: '#2f76ad', coatDark: '#225a89', coatShade: '#29689a', coatDeep: '#1c4c75', vest: '#ffbe3d', vestDark: '#f0a01f', shirt: '#ffffff', tie: '#ff5a52', tieDark: '#d63a45',
  trousers: '#6a6c8c', trousersShade: '#525372', trousersLight: '#8587a6', shoe: '#302c4b', shoeLight: '#6b668f', sole: '#1f1c36',
  paper: '#fffdf6', paperDark: '#e2dccd', line: '#b9b4c6', brass: '#ffd262', brassDark: '#d99a25',
  steel: '#dfe5f0', steelDark: '#aab4c9', green: '#36b37e', tongue: '#ff8f8a', mouth: '#7c2238', tea: '#c9772f',
  box: '#c98a4b', boxDark: '#8a5528', boxLight: '#dda263',
}

export class Brush {
  constructor(readonly c: CanvasRenderingContext2D) {
    c.lineCap = c.lineJoin = 'round'
  }

  /** Run `draw` with its own origin, rotation and scale. */
  at(x: number, y: number, turn: number, draw: () => void, sx = 1, sy = sx) {
    this.c.save()
    this.c.translate(x, y)
    if (turn) this.c.rotate(turn)
    if (sx !== 1 || sy !== 1) this.c.scale(sx, sy)
    draw()
    this.c.restore()
  }

  /** Draw once per side; right is 1, left is a mirror image. */
  both(draw: (side: 1 | -1) => void) {
    for (const side of [-1, 1] as const) this.at(0, 0, 0, () => draw(side), side, 1)
  }

  oval(x: number, y: number, rx: number, ry: number, color: string, turn = 0) {
    if (rx <= 0 || ry <= 0) return
    this.c.beginPath()
    this.c.ellipse(x, y, rx, ry, turn, 0, 2 * Math.PI)
    this.c.fillStyle = color
    this.c.fill()
  }

  box(x: number, y: number, w: number, h: number, r: number, color: string) {
    this.c.beginPath()
    this.c.roundRect(x, y, w, h, r)
    this.c.fillStyle = color
    this.c.fill()
  }

  /** Fill an SVG path. */
  path(d: string, color: string) {
    this.c.fillStyle = color
    this.c.fill(new Path2D(d))
  }

  /** Draw only inside an SVG path. */
  within(d: string, draw: () => void) {
    this.c.save()
    this.c.clip(new Path2D(d))
    draw()
    this.c.restore()
  }

  line(d: string, color: string, width: number) {
    this.c.strokeStyle = color
    this.c.lineWidth = width
    this.c.stroke(new Path2D(d))
  }
}
