import { mkdirSync, rmSync, writeFileSync, existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { includeSource, selection, stripSlices } from './scripts/slices'
import type { Plugin } from 'vite'

const backend = process.env.CARREL_API ?? 'http://127.0.0.1:4517'
const webRoot = resolve(__dirname)
const { names, hex } = selection(process.env.CARREL_SLICES)
const full = hex === selection().hex
const variant = resolve(webRoot, '.variants', hex)
const source = full ? join(webRoot, 'app') : join(variant, 'app')

// Compile the selected source graph before Nuxt scans pages, auto-imports,
// Vue macros or translations. Never modify the main checkout.
function prepare(dir: string, dest: string, prefix = '') {
  mkdirSync(dest, { recursive: true })
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const rel = prefix + entry.name
    if (!includeSource(rel, names)) continue
    const path = join(dir, entry.name)
    const out = join(dest, entry.name)
    if (entry.isDirectory()) prepare(path, out, rel + '/')
    else if (entry.isFile()) {
      const data = /\.(?:vue|ts|css)$/.test(path) ? stripSlices(readFileSync(path, 'utf8'), names, path) : readFileSync(path)
      writeFileSync(out, data)
    }
  }
}

if (!full) {
  rmSync(source, { recursive: true, force: true })
  prepare(join(webRoot, 'app'), source)
}

// Carrel runs 100% offline, so icon lookups never call the remote Iconify API.
// virtual:lucide-subset bundles only the Lucide icons referenced in @nuxt/ui and app/.
function iconCollections(): Plugin {
  const SUBSET = 'virtual:lucide-subset'
  const names = new Set<string>()

  const scan = (dir: string) => {
    if (!existsSync(dir)) return
    for (const f of readdirSync(dir)) {
      const p = join(dir, f)
      if (statSync(p).isDirectory()) scan(p)
      else if (/\.(m?js|ts|vue)$/.test(f)) {
        for (const m of readFileSync(p, 'utf8').matchAll(/i-lucide-([a-z0-9-]+)/g)) {
          names.add(m[1]!)
        }
      }
    }
  }

  return {
    name: 'carrel-icon-collections',
    resolveId(id) {
      if (id === SUBSET) return '\0' + id
      return undefined
    },
    load(id) {
      if (id === '\0' + SUBSET) {
        names.clear()
        scan(join(webRoot, 'node_modules/@nuxt/ui/dist'))
        scan(source)
        const all = JSON.parse(readFileSync(join(webRoot, 'node_modules/@iconify-json/lucide/icons.json'), 'utf8'))
        const icons: Record<string, unknown> = {}
        const aliases: Record<string, { parent: string }> = {}
        for (const n of names) {
          if (all.icons[n]) icons[n] = all.icons[n]
          else if (all.aliases?.[n]) {
            const parent = all.aliases[n].parent
            aliases[n] = all.aliases[n]
            if (all.icons[parent]) icons[parent] = all.icons[parent]
          }
        }
        return `export default ${JSON.stringify({ prefix: 'lucide', icons, aliases, width: all.width ?? 24, height: all.height ?? 24 })}`
      }
      return undefined
    },
  }
}

// wavedrom/lib/eva.js uses direct eval() to read inline <script> tags, which
// Carrel never needs.
function wavedromNoEval() {
  return {
    name: 'carrel-wavedrom-no-eval',
    load(id: string) {
      if (/[\\/]wavedrom[\\/]lib[\\/]eva\.js$/.test(id)) {
        return 'module.exports = function () { throw new Error("wavedrom eva is disabled in Carrel") };'
      }
      return undefined
    },
  }
}

export default defineNuxtConfig({
  compatibilityDate: '2025-07-15',
  ssr: false,
  devtools: { enabled: false },

  srcDir: source,

  experimental: {
    defaults: {
      nuxtLink: {
        prefetchOn: {
          interaction: true,
        },
      },
    },
  },

  modules: ['@nuxt/ui', '@pinia/nuxt', '@ui-sdk/vue/nuxt'],

  ui: {
    colorMode: false,
    fonts: false,
  },

  uiSdk: {
    prefix: 'Ui',
  },

  icon: {
    provider: 'none',
    clientBundle: {
      scan: false,
    },
  },

  css: ['~/assets/css/main.css'],

  app: {
    baseURL: '/',
    buildAssetsDir: '/assets/',
    rootId: 'app',
    rootAttrs: {
      class: 'isolate',
    },
    head: {
      title: 'Carrel',
      htmlAttrs: { lang: 'en' },
      meta: [
        { charset: 'utf-8' },
        { name: 'viewport', content: 'width=device-width, initial-scale=1.0' },
        { name: 'color-scheme', content: 'light dark' },
        { name: 'apple-mobile-web-app-title', content: 'Carrel' },
        { name: 'theme-color', content: '#f7f8fa', media: '(prefers-color-scheme: light)' },
        { name: 'theme-color', content: '#09090b', media: '(prefers-color-scheme: dark)' },
      ],
      link: [
        { rel: 'icon', type: 'image/svg+xml', href: './favicon.svg' },
        { rel: 'manifest', href: './manifest.webmanifest' },
        { rel: 'apple-touch-icon', href: './icons/apple-touch-icon.png' },
      ],
    },
  },

  router: {
    options: {
      hashMode: true,
    },
  },

  components: [
    { path: '~/components', pathPrefix: false },
  ],

  nitro: {
    preset: 'static',
    output: {
      publicDir: process.argv.includes('dev')
        ? resolve(__dirname, '.output/public')
        : resolve(full ? webRoot : variant, 'dist'),
    },
    prerender: {
      crawlLinks: false,
      routes: ['/'],
    },
  },

  devServer: {
    port: 5173,
  },

  typescript: {
    strict: true,
    tsConfig: {
      compilerOptions: {
        noUncheckedIndexedAccess: false,
        paths: {
          '@lucide/vue': ['./app/shims/lucide-vue.d.ts'],
        },
      },
    },
  },

  vite: {
    plugins: [iconCollections(), wavedromNoEval()],
    resolve: {
      // Share the lazy ESM renderer between markdown-it and diagram labels.
      // Keep subpath imports (notably the stylesheet) on normal resolution.
      alias: [{ find: /^katex$/, replacement: join(webRoot, 'node_modules/katex/dist/katex.mjs') }],
    },
    build: {
      chunkSizeWarningLimit: 900,
    },
    server: {
      proxy: {
        '/api': {
          target: backend,
          changeOrigin: false,
          configure: (proxy) => {
            proxy.on('proxyRes', (res) => {
              if (String(res.headers['content-type'] ?? '').startsWith('text/event-stream')) {
                res.headers['cache-control'] = 'no-cache'
                res.headers['x-accel-buffering'] = 'no'
              }
            })
          },
        },
      },
    },
  },
})
