import { createHash } from 'node:crypto'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'
import type { Plugin } from 'vite'

const backend = process.env.CARREL_API ?? 'http://127.0.0.1:4517'
const webRoot = resolve(__dirname)

// Carrel runs 100% offline, so icon lookups never call the remote Iconify API.
// virtual:lucide-subset holds core UI and subject icons (loaded at boot).
// lucide-all (2,100+ icons) and simple-icons (3,500+ brand logos) are emitted
// as lazy static JSON files fetched only when IconPicker opens or a course
// uses an icon outside the core subset.
function iconCollections(): Plugin {
  const SUBSET = 'virtual:lucide-subset'
  const ALL_URL = 'virtual:lucide-all-url'
  const SIMPLE_URL = 'virtual:simple-icons-url'
  const names = new Set<string>()
  let isBuild = false
  const emitted = new Map<string, { fileName: string; source: string }>()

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

  const buildLucideAllJson = () => {
    const all = JSON.parse(readFileSync(join(webRoot, 'node_modules/@iconify-json/lucide/icons.json'), 'utf8'))
    return JSON.stringify({
      prefix: 'lucide',
      icons: all.icons,
      aliases: all.aliases ?? {},
      width: all.width ?? 24,
      height: all.height ?? 24,
    })
  }

  const buildSimpleIconsJson = () => {
    const si = JSON.parse(readFileSync(join(webRoot, 'node_modules/@iconify-json/simple-icons/icons.json'), 'utf8'))
    const icons: Record<string, unknown> = {}
    for (const [k, v] of Object.entries(si.icons as Record<string, { body: string }>)) {
      if (v.body.length <= 7000) icons[k] = v
    }
    return JSON.stringify({
      prefix: 'si',
      icons,
      width: si.width ?? 24,
      height: si.height ?? 24,
    })
  }

  // Emit under assets/: a file written at the client build root is dropped by
  // the Nitro static copy, and the bundle asks for /assets/<file>.json.
  const registerJsonAsset = (key: string, baseName: string, builder: () => string) => {
    let entry = emitted.get(key)
    if (!entry) {
      const source = builder()
      const hash = createHash('sha256').update(source).digest('hex').slice(0, 8)
      entry = { fileName: `assets/${baseName}-${hash}.json`, source }
      emitted.set(key, entry)
    }
    return entry
  }

  return {
    name: 'carrel-icon-collections',
    configResolved(cfg) {
      isBuild = cfg.command === 'build'
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        if (req.url === '/@carrel-icons/lucide-all.json') {
          res.setHeader('Content-Type', 'application/json; charset=utf-8')
          res.end(buildLucideAllJson())
          return
        }
        if (req.url === '/@carrel-icons/simple-icons.json') {
          res.setHeader('Content-Type', 'application/json; charset=utf-8')
          res.end(buildSimpleIconsJson())
          return
        }
        next()
      })
    },
    resolveId(id) {
      if (id === SUBSET || id === ALL_URL || id === SIMPLE_URL) return '\0' + id
      return undefined
    },
    load(id) {
      if (id === '\0' + SUBSET) {
        names.clear()
        scan(join(webRoot, 'node_modules/@nuxt/ui/dist'))
        scan(join(webRoot, 'app'))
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
      if (id === '\0' + ALL_URL) {
        if (!isBuild) return 'export default "/@carrel-icons/lucide-all.json"'
        const entry = registerJsonAsset(ALL_URL, 'lucide-all', buildLucideAllJson)
        return `export default ${JSON.stringify('/' + entry.fileName)}`
      }
      if (id === '\0' + SIMPLE_URL) {
        if (!isBuild) return 'export default "/@carrel-icons/simple-icons.json"'
        const entry = registerJsonAsset(SIMPLE_URL, 'simple-icons', buildSimpleIconsJson)
        return `export default ${JSON.stringify('/' + entry.fileName)}`
      }
      return undefined
    },
    generateBundle() {
      for (const { fileName, source } of emitted.values()) {
        this.emitFile({ type: 'asset', fileName, source })
      }
    },
  }
}

// wavedrom/lib/eva.js uses direct eval() to parse inline <script type="WaveDrom">.
// Carrel only calls renderAny() with pre-parsed JSON, so stubbing eva.js avoids
// bundler eval warnings and dead code.
function wavedromNoEval(): Plugin {
  return {
    name: 'carrel-wavedrom-no-eval',
    load(id) {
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
      scan: true,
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
        { name: 'theme-color', content: '#faf9f7', media: '(prefers-color-scheme: light)' },
        { name: 'theme-color', content: '#0e0e10', media: '(prefers-color-scheme: dark)' },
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

  runtimeConfig: {
    public: {
      mock: process.env.VITE_MOCK === '1',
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
        : resolve(__dirname, 'dist'),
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
