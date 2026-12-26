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

/** Tells Bing, Yandex and others that a page changed (publish.sh). Public by design. */
const INDEXNOW_KEY = '5b7c5cf27207afb988cdf47670cdfe63'
/** The release behind the built-in download links. Change it after each release. */
const RELEASE = '0.3.5'
const SITE = 'https://carrel.alexabena.space'

/** Folder and browser code of each language, in menu order. English is the page at "/". */
export const languages: Record<string, Text> = { en, fr, es, pt, de, it, ar, zh }
const TAG: Record<string, string> = { pt: 'pt-BR', zh: 'zh-Hans' }
const tag = (code: string) => TAG[code] ?? code
/** What search engines match readers with. The Portuguese page serves Portugal too. */
const reader = (code: string) => code === 'pt' ? 'pt' : tag(code)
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

const alternates = (element: string) => [
  ...Object.keys(languages).map(code => `<${element} rel="alternate" hreflang="${reader(code)}" href="${SITE}${path(code)}"`),
  `<${element} rel="alternate" hreflang="x-default" href="${SITE}/"`,
]

/** What the page is about, for search engines: https://schema.org. Say only what the page itself says. */
function facts(code: string) {
  const { page } = languages[code]!
  const url = SITE + path(code), author = { '@type': 'Person', name: 'NinjaShadowBoy', url: 'https://github.com/NinjaShadowBoy' }
  return { '@context': 'https://schema.org', '@graph': [
    { '@type': 'WebSite', '@id': `${SITE}/#site`, name: 'Carrel', url: `${SITE}/` },
    {
      '@type': 'SoftwareApplication', '@id': `${SITE}/#app`, name: 'Carrel', url, description: page.description,
      applicationCategory: 'EducationalApplication', operatingSystem: 'Windows, macOS, Linux', softwareVersion: RELEASE,
      downloadUrl: `${url}#download`, image: `${SITE}/icon-512.png`, inLanguage: ['en', 'fr'], isAccessibleForFree: true,
      screenshot: ['open', 'calibration', 'guess', 'sure'].map(name => `${SITE}/media/${name}.webp`),
      offers: { '@type': 'Offer', price: 0, priceCurrency: 'EUR' }, author, sameAs: 'https://github.com/NinjaShadowBoy/carrel',
    },
    {
      '@type': 'VideoObject', name: `Carrel: ${page.filmTitle}`, description: page.filmLabel, inLanguage: 'en',
      thumbnailUrl: `${SITE}/media/tour.webp`, contentUrl: `${SITE}/media/tour.mp4`, uploadDate: '2026-12-25T03:35:00+01:00', duration: 'PT48S',
    },
  ] }
}

const preload = (font: string) => `<link rel="preload" href="/fonts/${font}.woff2" as="font" type="font/woff2" crossorigin>`

export function render(template: string, code: string, style = '') {
  const { name, page, live } = languages[code]!
  const html: Record<string, string> = {
    code, name, lang: tag(code), dir: code === 'ar' ? 'rtl' : 'ltr', path: path(code), release: RELEASE,
    head: [
      ...code === 'en' ? [redirect] : [],
      `<link rel="canonical" href="${SITE}${path(code)}">`,
      ...alternates('link').map(link => `${link}>`),
    ].join('\n'),
    style,
    // Arabic and Chinese titles use the system's own font: see style.css.
    fonts: ['inter', ...['ar', 'zh'].includes(code) ? [] : ['source-serif-4']].map(preload).join('\n'),
    data: `<script type="application/ld+json">${JSON.stringify(facts(code)).replaceAll('<', '\\u003c')}</script>`,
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

/** Every page with its translations. `changed` is a date such as 2026-12-26. */
export const sitemap = (changed: string) => `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${Object.keys(languages).map(code => `<url><loc>${SITE}${path(code)}</loc><lastmod>${changed}</lastmod>
${alternates('xhtml:link').map(link => `${link}/>`).join('\n')}
</url>`).join('\n')}
</urlset>
`

/** GitHub Pages shows this for any address that does not exist. */
const lost = (style: string) => `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>Page not found · Carrel</title>
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<style>${style}</style>
</head>
<body class="hero">
<main class="band">
<p><a class="brand" href="/"><img src="/favicon.svg" alt="" width="32" height="32">Carrel</a></p>
<div class="pitch"><h1>This page does not exist</h1>
<p class="get"><a class="button" href="/">Go to the home page</a></p>
<p>${Object.entries(languages).map(([code, { name }]) => `<a href="${path(code)}" lang="${tag(code)}">${name}</a>`).join(' · ')}</p></div>
</main>
</body>
</html>
`

if (import.meta.main) {
  process.chdir(import.meta.dir)
  await rm('dist', { recursive: true, force: true })
  await mkdir('dist')
  for (const file of ['.nojekyll', 'CNAME', 'favicon.svg', 'fonts', 'media']) await cp(file, `dist/${file}`, { recursive: true })
  await cp('../src-tauri/icons/icon.ico', 'dist/favicon.ico')
  await cp('../web/public/icons/apple-touch-icon.png', 'dist/apple-touch-icon.png')
  await cp('../web/public/icons/icon-512.png', 'dist/icon-512.png')
  // The styles go inside each page, so that nothing delays the first paint.
  const style = (await Bun.file('style.css').text()).replace(/\/\*.*?\*\/\n?/gs, '').trim()
  const changed = (await Bun.$`git log -1 --format=%cs -- .`.text()).trim()
  await Bun.write('dist/sitemap.xml', sitemap(changed))
  await Bun.write('dist/robots.txt', `User-agent: *\nAllow: /\n\nSitemap: ${SITE}/sitemap.xml\n`)
  await Bun.write(`dist/${INDEXNOW_KEY}.txt`, INDEXNOW_KEY)
  await Bun.write('dist/404.html', lost(style))
  const template = await Bun.file('page.html').text()
  for (const code of Object.keys(languages)) await Bun.write(`dist${path(code)}index.html`, render(template, code, style))
  const { success, logs } = await Bun.build({ entrypoints: ['main.ts'], outdir: 'dist', minify: true, target: 'browser' })
  if (!success) throw new AggregateError(logs, 'main.ts did not build')
}
