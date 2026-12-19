import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { render, waitFor } from '@testing-library/vue'
import { defineComponent, h } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import DiagramFigure from '~/components/lesson/DiagramFigure.vue'
import { i18n } from '~/i18n'

describe('DiagramFigure safe post-hydration rendering', () => {
  const originalFetch = globalThis.fetch

  beforeEach(() => {
    setActivePinia(createPinia())
    vi.restoreAllMocks()
  })

  afterEach(() => {
    globalThis.fetch = originalFetch
  })

  it('sanitizes fetched SVG payloads, hydrates bilingual labels, and blocks javascript credit URLs', async () => {
    const hostileSvg = [
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 60" data-carrel-theme="adaptive">',
      '  <script>window.__xss = true</script>',
      '  <iframe src="https://evil.example"></iframe>',
      '  <rect id="box" x="10" y="10" width="40" height="30" onclick="alert(1)" />',
      '  <text x="60" y="30" data-label-id="lbl">Fallback</text>',
      '</svg>',
    ].join('\n')

    const sidecar = {
      labels: { lbl: { en: 'Safe Label', fr: 'Libellé sûr' } },
      credits: [
        { asset: 'safe-art', author: 'Alice', license: 'CC-BY', url: 'https://example.org/alice' },
        { asset: 'evil-art', author: 'Mallory', license: 'MIT', url: 'javascript:alert(1)' },
      ],
    }

    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.endsWith('.svg')) {
        return new Response(hostileSvg, { status: 200, headers: { 'content-type': 'image/svg+xml' } })
      }
      if (url.endsWith('.fig.json')) {
        return new Response(JSON.stringify(sidecar), { status: 200, headers: { 'content-type': 'application/json' } })
      }
      return new Response('not found', { status: 404 })
    }) as typeof fetch

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: '/', component: { template: '<div />' } }],
    })

    const Wrapper = defineComponent({
      setup() {
        return () =>
          h(DiagramFigure, {
            course: 'GDGE',
            lesson: 'l1',
            lang: 'en',
            diagram: { src: 'diagrams/demo.svg', caption: { en: 'Demo figure', fr: 'Figure démo' } },
          })
      },
    })

    const { container } = render(Wrapper, {
      global: {
        plugins: [i18n, router],
        stubs: {
          Icon: true,
          UPopover: { template: '<div><slot /></div>' },
          UButton: { template: '<button><slot /></button>' },
          UTextarea: true,
          ImageLightbox: true,
        },
      },
    })

    await waitFor(() => {
      expect(container.querySelector('.svg-inner svg [data-label-id="lbl"]')?.textContent).toBe('Safe Label')
    })

    const svg = container.querySelector('.svg-inner svg')!
    expect(svg.querySelector('script')).toBeNull()
    expect(svg.querySelector('iframe')).toBeNull()
    expect(svg.querySelector('#box')?.getAttribute('onclick')).toBeNull()

    // Safe https link renders as <a>, javascript: URL does not
    const links = Array.from(container.querySelectorAll('.credits a'))
    expect(links).toHaveLength(1)
    expect(links[0]?.getAttribute('href')).toBe('https://example.org/alice')
    expect(container.querySelector('.credits')?.textContent).toContain('Mallory')
    expect(container.textContent).toContain('Demo figure')
  })
})
