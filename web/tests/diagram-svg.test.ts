import { beforeAll, describe, expect, it } from 'vitest'
import { hydrateDiagramSvg, sanitizeDiagramSvg } from '~/lib/diagramSvg'
import { loadMath, mathReady } from '~/lib/mathAssets'

function mountHtml(html: string): HTMLDivElement {
  const host = document.createElement('div')
  host.innerHTML = html
  return host
}

describe('diagramSvg post-hydration XSS sanitization & KaTeX preservation', () => {
  beforeAll(async () => {
    await loadMath()
    mathReady.value = true
  })

  it('keeps shapes drawn with <use> from the same file only', () => {
    const { html } = hydrateDiagramSvg(
      '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 9 9">' +
        '<defs><g id="pclk"><path d="M0,20 0,0 20,0"/></g></defs>' +
        '<use xlink:href="#pclk" transform="translate(40)"/><use xlink:href="https://evil.example/a.svg#x"/></svg>',
      { lang: 'en' },
    )
    expect(html).toContain('transform="translate(40)"')
    expect(html.match(/M0,20 0,0 20,0/g)).toHaveLength(2)
    expect(html).not.toContain('evil.example')
  })

  it('neutralizes <img onerror> injected in data-math while preserving valid KaTeX math', () => {
    const rawSvg = [
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 100" data-carrel-theme="adaptive">',
      '  <text x="20" y="50" data-math="&lt;img src=x onerror=alert(1)&gt; $x^2$">placeholder</text>',
      '</svg>',
    ].join('\n')

    const { html, adaptive } = hydrateDiagramSvg(rawSvg, { lang: 'en' })
    const finalHtml = sanitizeDiagramSvg(html)
    const dom = mountHtml(finalHtml)

    expect(adaptive).toBe(true)
    // No injected HTML element or executable event handler may exist
    expect(finalHtml).not.toMatch(/<img\b/i)
    expect(finalHtml).not.toMatch(/<script\b/i)
    expect(dom.querySelector('img')).toBeNull()
    expect(dom.querySelector('script')).toBeNull()
    expect(dom.querySelector('[onerror], [onload], [onclick]')).toBeNull()

    // Valid KaTeX output (foreignObject, .katex wrapper, MathML) must survive cleanly
    expect(dom.querySelector('foreignObject')).not.toBeNull()
    expect(dom.querySelector('.katex')).not.toBeNull()
    expect(dom.querySelector('math')).not.toBeNull()
    expect(finalHtml).toContain('x^2')
  })

  it('neutralizes <script> and <img onerror> injected via .labels.json sidecar while preserving KaTeX math', () => {
    const rawSvg = [
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 100">',
      '  <text x="10" y="40" data-label-id="eq1">Old label</text>',
      '</svg>',
    ].join('\n')

    const { html } = hydrateDiagramSvg(rawSvg, {
      lang: 'en',
      sidecar: {
        labels: {
          eq1: {
            en: '<script>alert(1)</script><img src=x onerror=alert(2)> Energy $E = mc^2$',
          },
        },
      },
    })
    const dom = mountHtml(html)

    expect(html).not.toMatch(/<script\b/i)
    expect(html).not.toMatch(/<img\b/i)
    expect(dom.querySelector('script')).toBeNull()
    expect(dom.querySelector('img')).toBeNull()
    expect(dom.querySelector('[onerror], [onload], [onclick]')).toBeNull()
    expect(html).toContain('Energy')
    expect(dom.querySelector('.katex')).not.toBeNull()
    expect(dom.querySelector('math')).not.toBeNull()
    expect(html).toContain('E = mc^2')
  })

  it('strips raw <script>, <img onerror> in foreignObject, event handlers, and javascript: href/xlink:href', () => {
    const maliciousSvg = [
      '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" onload="alert(1)" viewBox="0 0 200 100">',
      '  <script>alert("xss")</script>',
      '  <a xlink:href="javascript:alert(2)" href="javascript:alert(3)"><rect width="50" height="50" onclick="alert(4)"/></a>',
      '  <foreignObject width="100" height="30"><div xmlns="http://www.w3.org/1999/xhtml"><img src="x" onerror="alert(5)"/><script>alert(6)</script>safe</div></foreignObject>',
      '  <text x="10" y="50" data-math="$\\alpha + \\beta$">math</text>',
      '</svg>',
    ].join('\n')

    const { html } = hydrateDiagramSvg(maliciousSvg, { lang: 'en' })
    const dom = mountHtml(html)

    expect(html).not.toMatch(/<script\b/i)
    expect(html).not.toMatch(/<img\b/i)
    expect(html).not.toMatch(/\bonload\s*=/i)
    expect(html).not.toMatch(/\bonclick\s*=/i)
    expect(html).not.toMatch(/\bonerror\s*=/i)
    expect(html).not.toMatch(/javascript:/i)
    expect(dom.querySelector('script')).toBeNull()
    expect(dom.querySelector('img')).toBeNull()
    expect(dom.querySelector('.katex')).not.toBeNull()
    expect(html).toContain('\\alpha + \\beta')
  })
})
