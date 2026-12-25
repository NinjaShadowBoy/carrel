// Builds the landing page into dist/: page.html once per language, the bundled
// script, and the files that are served as they are.
import { cp, mkdir, rm } from 'node:fs/promises'
import { size } from './size'
import ar from './text/ar'
import de from './text/de'
import en, { type Text } from './text/en'
import es from './text/es'
import fr from './text/fr'
import it from './text/it'
import pt from './text/pt'
import zh from './text/zh'

/** The release behind the built-in download links. Change it after each release. */
const RELEASE = '0.3.5'
const SITE = 'https://carrel.alexabena.space'

/** Folder and browser code of each language, in menu order. English is the page at "/". */
export const languages: Record<string, Text> = { en, fr, es, pt, de, it, ar, zh }
const TAG: Record<string, string> = { pt: 'pt-BR', zh: 'zh-Hans' }
const tag = (code: string) => TAG[code] ?? code
const path = (code: string) => code === 'en' ? '/' : `/${code}/`

const escape = (text: string) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;')
/** French puts a space before some signs, German before %: never break the line there. */
const glue = (text: string) => text.replace(/ (?=[:;?!%»])/g, '\u00a0').replace(/(?<=«) /g, '\u00a0').replace(/(?<=\d) (?=\d)/g, '\u00a0')

// The page at "/" sends visitors to the first of their languages the site has,
// unless they picked one from the menu. The other pages never redirect, so a
// shared link opens in the language it was shared in.
const redirect = `<script>(function(){try{var w=localStorage.getItem('language')}catch(e){}
var have=${JSON.stringify(Object.keys(languages))},want=w?[w]:navigator.languages||[]
for(var i=0;i<want.length;i++){var c=want[i].slice(0,2).toLowerCase();if(have.indexOf(c)<0)continue
if(c!='en')location.replace('/'+c+'/'+location.search+location.hash);break}})()</script>`

export function render(template: string, code: string) {
  const { name, page, live } = languages[code]!
  const html: Record<string, string> = {
    code, name, lang: tag(code), dir: code === 'ar' ? 'rtl' : 'ltr', path: path(code), release: RELEASE,
    head: [
      ...code === 'en' ? [redirect] : [],
      `<link rel="canonical" href="${SITE}${path(code)}">`,
      ...Object.keys(languages).map(other => `<link rel="alternate" hreflang="${tag(other)}" href="${SITE}${path(other)}">`),
      `<link rel="alternate" hreflang="x-default" href="${SITE}/">`,
    ].join('\n'),
    menu: Object.entries(languages).map(([other, { name }]) =>
      `<li><a href="${path(other)}" hreflang="${other}" lang="${tag(other)}"${other === code ? ' aria-current="page"' : ''}>${name}</a></li>`).join(''),
    live: glue(JSON.stringify(live)).replaceAll('<', '\\u003c'),
  }
  for (const [key, words] of Object.entries(page)) html[key] = escape(glue(words))
  return template.replace(/\{\{(\w+)(?: (\d+))?\}\}/g, (slot, key, megabytes) => {
    if (key === 'size') return size(tag(code), Number(megabytes))
    if (html[key] === undefined) throw new Error(`text/${code}.ts has nothing for ${slot}`)
    return html[key]
  })
}

if (import.meta.main) {
  process.chdir(import.meta.dir)
  await rm('dist', { recursive: true, force: true })
  await mkdir('dist')
  for (const file of ['.nojekyll', 'CNAME', 'favicon.svg', 'fonts', 'media', 'style.css']) await cp(file, `dist/${file}`, { recursive: true })
  const template = await Bun.file('page.html').text()
  for (const code of Object.keys(languages)) await Bun.write(`dist${path(code)}index.html`, render(template, code))
  const { success, logs } = await Bun.build({ entrypoints: ['main.ts'], outdir: 'dist', minify: true, target: 'browser' })
  if (!success) throw new AggregateError(logs, 'main.ts did not build')
}
