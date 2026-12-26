import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { languages, render, sitemap } from '../../site/build'

const template = readFileSync(resolve(__dirname, '../../site/page.html'), 'utf8')
const english = languages.en!

describe('landing page languages', () => {
  it('uses every English text', () => {
    expect(Object.keys(english.page).filter(key => !template.includes(`{{${key}}}`))).toEqual([])
  })

  it.each(Object.keys(languages))('says everything in %s', (code) => {
    const { page, live } = languages[code]!
    expect(Object.keys(page).sort()).toEqual(Object.keys(english.page).sort())
    for (const [key, words] of Object.entries(english.live)) {
      const translated = live[key as keyof typeof live]
      expect([translated].flat(), key).toHaveLength([words].flat().length)
      expect(String(translated).match(/\{\w+\}/g), key).toEqual(String(words).match(/\{\w+\}/g))
    }
    expect([...Object.values(page), ...Object.values(live).flat()].filter(words => !words.trim())).toEqual([])
    expect(render(template, code)).not.toContain('{{')
  })

  it('only redirects from the English page', () => {
    expect(render(template, 'en')).toContain('location.replace')
    expect(render(template, 'fr')).not.toContain('location.replace')
  })
})

describe('landing page in search results', () => {
  const pages = Object.keys(languages).map(code => ({ code, html: render(template, code) }))
  const only = (html: string, pattern: RegExp) => [...html.matchAll(pattern)].map(match => match[1]!)

  it.each(pages)('fits its title and description in $code', ({ code, html }) => {
    const { title, description } = languages[code]!.page
    // Chinese characters are twice as wide.
    const width = (text: string) => [...text].reduce((sum, sign) => sum + (/[\u3000-\uffef]/.test(sign) ? 2 : 1), 0)
    expect(width(title)).toBeLessThanOrEqual(60)
    expect(width(description)).toBeLessThanOrEqual(160)
    expect(only(html, /<(h1)>/g)).toHaveLength(1)
  })

  it('gives every language its own title and description', () => {
    for (const key of ['title', 'description'] as const) {
      expect(new Set(Object.values(languages).map(({ page }) => page[key])).size).toBe(pages.length)
    }
  })

  it.each(pages)('describes the app to search engines in $code', ({ code, html }) => {
    const [data] = only(html, /<script type="application\/ld\+json">(.*?)<\/script>/g)
    const graph = JSON.parse(data!)['@graph'] as Record<string, unknown>[]
    expect(graph.map(item => item['@type'])).toEqual(['WebSite', 'SoftwareApplication', 'VideoObject'])
    expect(graph[1]!.description).toBe(languages[code]!.page.description)
  })

  it('lists the same translations on every page and in the sitemap', () => {
    const map = sitemap('2026-01-02')
    const addresses = only(map, /<loc>(.*?)<\/loc>/g)
    expect(addresses).toEqual(pages.map(({ html }) => only(html, /<link rel="canonical" href="(.*?)">/g)[0]))
    for (const { html } of pages) {
      const translations = only(html, /<link rel="alternate" (hreflang=".*?" href=".*?")>/g)
      expect(translations).toHaveLength(pages.length + 1)
      for (const translation of translations) expect(map.split(translation)).toHaveLength(pages.length + 1)
    }
  })
})
