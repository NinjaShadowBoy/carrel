// Flat shapes: one fill each, no outlines and no gradients.
export const INK = '#2a2740'
export const COLORS = {
  ink: INK, stripe: '#33304d', fur: '#a5a3ba', furDark: '#86849f', face: '#fffaf0', blush: '#ffb3a1',
  coat: '#2f6690', coatDark: '#234f73', vest: '#ffb938', vestDark: '#eb9c1c', tie: '#f4544c', tieDark: '#cc3340',
  glove: '#ffffff', gloveDark: '#cfcadf', trousers: '#4a4763', shoe: '#2f2b45', shoeLight: '#5b5775',
  paper: '#fffdf6', paperDark: '#e2dccd', line: '#b9b4c6', wood: '#ffb938', brass: '#ffd262', brassDark: '#d99a25',
  steel: '#dfe5f0', steelDark: '#aab4c9', green: '#36b37e', tongue: '#ff8f8a', mouth: '#7c2238',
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

  line(d: string, color: string, width: number) {
    this.c.strokeStyle = color
    this.c.lineWidth = width
    this.c.stroke(new Path2D(d))
  }
}
