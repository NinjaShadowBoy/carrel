import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { languages, render } from '../../site/build'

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
