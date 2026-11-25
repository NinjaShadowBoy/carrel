<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { Tabs, TabsList, TabsTab } from '@ui-sdk/vue/tabs'
import Icon from '../Icon.vue'
import ImageLightbox from '../ui/ImageLightbox.vue'
import type { DiagramBlock, DiagramCredit, DiagramRef, DiagramVariant, GlossaryTerm, Lang } from '../../api/types'
import { api, ApiError, examAssetUrl, lessonAssetUrl } from '../../api/client'
import { resolveText } from '../../lib/text'
import { reportClientError } from '../../lib/diag'
import { isTierBEngine, renderTierB, type TierBFigure } from '../../lib/engines'
import {
  getCourseGlossary,
  hydrateDiagramSvg,
  sanitizeDiagramSvg,
  type DiagramSidecar,
} from '../../lib/diagramSvg'
import { useCourseOptional } from '../../stores/course'
import { app } from '../../stores/app'
import { reportError, toast } from '../../stores/toasts'

const props = defineProps<{
  diagram?: DiagramBlock
  diagramRef?: DiagramRef
  course: string
  lesson?: string
  lang?: Lang
  examMode?: boolean
  hotspotTargets?: string[]
  selectedRegion?: string | null
  correctRegion?: string | null
  paperMode?: boolean
}>()

const emit = defineEmits<{ selectRegion: [regionId: string] }>()

const router = useRouter()
const { t } = useI18n()
const ctx = useCourseOptional()

const primaryLang = computed<Lang>(() => ctx?.primary.value ?? app.info?.settings.ui_lang ?? 'en')
const activeLang = computed<Lang>(() => props.lang ?? ctx?.lang.value ?? primaryLang.value)

const rawSrc = computed(() => props.diagramRef?.src ?? props.diagram?.src ?? '')
const captionText = computed(() => {
  const cap = props.diagramRef?.caption ?? props.diagram?.caption
  if (!cap) return ''
  return resolveText(cap, activeLang.value, primaryLang.value).text
})
const maskIds = computed(() => props.diagramRef?.mask ?? props.diagram?.mask)
const highlightIds = computed(() => props.diagramRef?.highlight)
const alt = computed(() => captionText.value || rawSrc.value)

// Base name for lesson diagrams (used for variants & redraw API)
const lessonBaseName = computed(() => {
  if (props.examMode || !props.lesson) return ''
  return rawSrc.value.replace(/^diagrams\//, '').replace(/\.(svg|puml|d2|fig\.json)$/, '')
})

// Variants state (lesson mode only)
const variants = ref<DiagramVariant[]>([])
const activeVariantId = ref<string>('original')
const activeVariantSrc = computed(() => {
  if (!variants.value.length) return lessonBaseName.value
  const found = variants.value.find((v) => v.id === activeVariantId.value)
  return found?.src ?? lessonBaseName.value
})

interface ResolvedUrls {
  svg: string
  figJson: string
  labelsJson: string
  cacheTarget: { scope: 'lesson' | 'exam'; lesson?: string; name: string } | null
}

const assetUrls = computed<ResolvedUrls>(() => {
  const s = rawSrc.value
  if (!s) return { svg: '', figJson: '', labelsJson: '', cacheTarget: null }

  if (props.examMode) {
    const lessonMatch = /^lesson:([^/]+)\/(.+)$/.exec(s)
    if (lessonMatch) {
      const lid = lessonMatch[1]
      const base = lessonMatch[2].replace(/^diagrams\//, '').replace(/\.(svg|puml|d2|fig\.json)$/, '')
      return {
        svg: lessonAssetUrl(props.course, lid, `diagrams/${base}.svg`),
        figJson: lessonAssetUrl(props.course, lid, `diagrams/${base}.fig.json`),
        labelsJson: lessonAssetUrl(props.course, lid, `diagrams/${base}.labels.json`),
        cacheTarget: { scope: 'lesson', lesson: lid, name: base },
      }
    }
    const base = s.replace(/^(exam\/)?diagrams\//, '').replace(/\.(svg|puml|d2|fig\.json)$/, '')
    return {
      svg: examAssetUrl(props.course, `diagrams/${base}.svg`),
      figJson: examAssetUrl(props.course, `diagrams/${base}.fig.json`),
      labelsJson: examAssetUrl(props.course, `diagrams/${base}.labels.json`),
      cacheTarget: { scope: 'exam', name: base },
    }
  }

  if (!props.lesson) return { svg: '', figJson: '', labelsJson: '', cacheTarget: null }
  const base = activeVariantSrc.value || lessonBaseName.value
  return {
    svg: lessonAssetUrl(props.course, props.lesson, `diagrams/${base}.svg`),
    figJson: lessonAssetUrl(props.course, props.lesson, `diagrams/${base}.fig.json`),
    labelsJson: lessonAssetUrl(props.course, props.lesson, `diagrams/${base}.labels.json`),
    cacheTarget: { scope: 'lesson', lesson: props.lesson, name: base },
  }
})

// Fetch & hydration state
const rawSvgText = ref<string | null>(null)
const sidecar = ref<DiagramSidecar | null>(null)
const failed = ref(false)
const zoomed = ref(false)

const hydrated = computed(() => {
  if (!rawSvgText.value) return { html: '', adaptive: false }
  const sanitized = sanitizeDiagramSvg(rawSvgText.value)
  return hydrateDiagramSvg(sanitized, {
    lang: activeLang.value,
    primaryLang: primaryLang.value,
    sidecar: sidecar.value,
    mask: maskIds.value,
    highlight: highlightIds.value,
    hotspotTargets: props.hotspotTargets,
    selectedRegion: props.selectedRegion,
    correctRegion: props.correctRegion,
    paperMode: props.paperMode,
  })
})

const hydratedHtml = computed(() => hydrated.value.html)
const isAdaptive = computed(() => hydrated.value.adaptive)
const credits = computed<DiagramCredit[]>(() => sidecar.value?.credits ?? [])

let fetchSeq = 0

async function loadSvgAndSidecar() {
  const urls = assetUrls.value
  const seq = ++fetchSeq
  failed.value = false
  rawSvgText.value = null
  sidecar.value = null
  if (!urls.svg || urls.svg.startsWith('data:')) return

  try {
    const res = await fetch(urls.svg)
    if (seq !== fetchSeq) return
    if (res.ok) {
      const text = await res.text()
      if (seq !== fetchSeq) return
      if (text.trim().startsWith('<svg') || text.includes('<svg')) {
        rawSvgText.value = text
      }
    }
  } catch {
    // Fall back to <img> rendering
  }

  // Fetch sidecar (.fig.json or .labels.json)
  let loadedFig: TierBFigure | null = null
  try {
    const r1 = await fetch(urls.figJson)
    if (seq !== fetchSeq) return
    if (r1.ok) {
      loadedFig = (await r1.json()) as TierBFigure
      sidecar.value = loadedFig
    }
  } catch {
    // ignore
  }
  if (!loadedFig) {
    try {
      const r2 = await fetch(urls.labelsJson)
      if (seq !== fetchSeq) return
      if (r2.ok) {
        const data = (await r2.json()) as DiagramSidecar
        if (seq === fetchSeq) sidecar.value = data
      }
    } catch {
      // ignore
    }
  }

  // Tier B lazy browser rendering + silent SVG snapshot cache when .svg is missing
  if (!rawSvgText.value && loadedFig && isTierBEngine(loadedFig.engine)) {
    try {
      const svg = await renderTierB(loadedFig, activeLang.value, primaryLang.value)
      if (seq !== fetchSeq) return
      if (svg) {
        rawSvgText.value = svg
        failed.value = false
        if (
          urls.cacheTarget &&
          import.meta.env.MODE !== 'mock' &&
          import.meta.env.VITE_MOCK !== '1'
        ) {
          void api
            .cacheDiagramSvg(props.course, { ...urls.cacheTarget, svg })
            .catch((err) => {
              // Guests / read-only devices (401/403) and offline (0) render client-side only.
              if (err instanceof ApiError && (err.status === 401 || err.status === 403 || err.status === 0)) {
                return
              }
              const msg = err instanceof Error ? err.message : String(err)
              reportClientError({ kind: 'diagram', message: `cacheDiagramSvg ${urls.cacheTarget?.name}: ${msg}` })
            })
        }
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      reportClientError({ kind: 'diagram', message: `renderTierB(${loadedFig.engine}): ${msg}` })
    }
  }
}

async function loadVariants() {
  if (props.examMode || !props.lesson || !lessonBaseName.value) {
    variants.value = []
    return
  }
  try {
    const manifest = await api.diagramVariants(props.course, props.lesson, lessonBaseName.value)
    variants.value = manifest.variants ?? []
    activeVariantId.value = manifest.active || 'original'
  } catch {
    variants.value = []
  }
}

watch(
  () => [props.course, props.lesson, lessonBaseName.value, props.examMode],
  () => {
    loadVariants()
  },
  { immediate: true },
)

watch(
  () => assetUrls.value.svg,
  () => {
    loadSvgAndSidecar()
  },
  { immediate: true },
)

// Variant switching & deletion
async function selectVariant(vid: string) {
  if (!props.lesson || !lessonBaseName.value) return
  activeVariantId.value = vid
  try {
    await api.setActiveDiagramVariant(props.course, props.lesson, lessonBaseName.value, vid)
  } catch (e) {
    reportError(e)
  }
}

async function removeVariant(vid: string) {
  if (!props.lesson || !lessonBaseName.value || vid === 'original') return
  try {
    const manifest = await api.deleteDiagramVariant(props.course, props.lesson, lessonBaseName.value, vid)
    variants.value = manifest.variants ?? []
    activeVariantId.value = manifest.active || 'original'
  } catch (e) {
    reportError(e)
  }
}

function variantLabel(v: DiagramVariant): string {
  if (v.label) return resolveText(v.label, activeLang.value, primaryLang.value).text
  if (v.id === 'original') return t('lesson.variantOriginal')
  if (v.preset) {
    const key = `lesson.redrawPreset.${v.preset}`
    const translated = t(key)
    if (translated !== key) return translated
  }
  return v.id
}

// "Redraw clearer" popover
const redrawOpen = ref(false)
const redrawBusy = ref(false)
const customMode = ref(false)
const customNote = ref('')

const PRESETS = ['simplify', 'redraw_clean', 'step_by_step', 'custom'] as const

async function submitRedraw(preset: string) {
  if (!props.lesson || !lessonBaseName.value) return
  if (preset === 'custom' && !customMode.value) {
    customMode.value = true
    return
  }
  redrawBusy.value = true
  try {
    await api.redrawDiagram(props.course, props.lesson, lessonBaseName.value, {
      preset,
      note: preset === 'custom' ? customNote.value.trim() : undefined,
      lang: activeLang.value,
    })
    toast({ kind: 'info', title: t('lesson.redrawStarted') })
    redrawOpen.value = false
    customMode.value = false
    customNote.value = ''
  } catch (e) {
    reportError(e)
  } finally {
    redrawBusy.value = false
  }
}

// Glossary hover popover (lesson mode only)
const svgContainerEl = ref<HTMLElement | null>(null)
const hoveredTerm = ref<{ term: string; def: string; x: number; y: number } | null>(null)
let glossaryMap: Map<string, GlossaryTerm> | null = null

async function onSvgPointerOver(ev: MouseEvent) {
  if (props.examMode) return
  const target = (ev.target as Element | null)?.closest?.('[data-term]')
  if (!target) {
    hoveredTerm.value = null
    return
  }
  const termId = target.getAttribute('data-term')
  if (!termId) return
  if (!glossaryMap) {
    glossaryMap = await getCourseGlossary(props.course)
  }
  const entry = glossaryMap.get(termId)
  if (!entry) return
  const container = svgContainerEl.value
  if (!container) return
  const cr = container.getBoundingClientRect()
  const tr = target.getBoundingClientRect()
  hoveredTerm.value = {
    term: resolveText(entry.term, activeLang.value, primaryLang.value).text,
    def: resolveText(entry.definition, activeLang.value, primaryLang.value).text,
    x: Math.max(8, Math.min(cr.width - 240, tr.left - cr.left + tr.width / 2 - 110)),
    y: Math.max(8, tr.top - cr.top - 8),
  }
}

function onSvgPointerLeave() {
  hoveredTerm.value = null
}

function zoom() {
  zoomed.value = true
}

const isHotspotActive = computed(
  () => !props.paperMode && (props.hotspotTargets?.length ?? 0) > 0,
)

function onSvgClick(ev: MouseEvent) {
  if (props.hotspotTargets?.length && !props.paperMode) {
    const target = (ev.target as Element | null)?.closest?.('[data-region]')
    const rid = target?.getAttribute('data-region')
    if (rid && props.hotspotTargets.includes(rid)) {
      if (!props.correctRegion) {
        emit('selectRegion', rid)
      }
      return
    }
  }
  zoom()
}

// Overlay crisp lettered circles A, B, C... over hotspotTargets in paperMode
const PAPER_LETTERS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'
watch(
  [hydratedHtml, () => props.paperMode, () => props.hotspotTargets],
  async () => {
    if (!props.paperMode || !props.hotspotTargets?.length) return
    await nextTick()
    const svg = svgContainerEl.value?.querySelector('svg')
    if (!svg) return
    for (const old of Array.from(svg.querySelectorAll('.carrel-hotspot-paper-badge'))) {
      old.remove()
    }
    const SVG_NS = 'http://www.w3.org/2000/svg'
    props.hotspotTargets.forEach((rid, idx) => {
      const escaped = rid.replace(/["\\]/g, '\\$&')
      const el = svg.querySelector(`[data-region="${escaped}"]`) as SVGGraphicsElement | null
      if (!el || typeof el.getBBox !== 'function') return
      try {
        const box = el.getBBox()
        if (!Number.isFinite(box.x) || !Number.isFinite(box.y)) return
        const cx = box.x + box.width / 2
        const cy = box.y + box.height / 2
        const g = document.createElementNS(SVG_NS, 'g')
        g.setAttribute('class', 'carrel-hotspot-paper-badge')
        const circle = document.createElementNS(SVG_NS, 'circle')
        circle.setAttribute('cx', cx.toFixed(1))
        circle.setAttribute('cy', cy.toFixed(1))
        circle.setAttribute('r', '11')
        circle.setAttribute('fill', '#ffffff')
        circle.setAttribute('stroke', '#18181b')
        circle.setAttribute('stroke-width', '1.8')
        const text = document.createElementNS(SVG_NS, 'text')
        text.setAttribute('x', cx.toFixed(1))
        text.setAttribute('y', (cy + 4).toFixed(1))
        text.setAttribute('text-anchor', 'middle')
        text.setAttribute('fill', '#18181b')
        text.setAttribute('font-size', '12')
        text.setAttribute('font-weight', '700')
        text.setAttribute('font-family', 'system-ui, sans-serif')
        text.textContent = PAPER_LETTERS[idx] ?? String(idx + 1)
        g.appendChild(circle)
        g.appendChild(text)
        svg.appendChild(g)
      } catch {
        // Ignore elements whose bounding box cannot be computed
      }
    })
  },
  { flush: 'post' },
)

// Zero-token "Drill this diagram" button (lesson mode only)
const drillBusy = ref(false)
const canDrill = computed(() => {
  if (props.examMode || !props.lesson || !lessonBaseName.value || !sidecar.value) return false
  if (Object.keys(sidecar.value.labels ?? {}).length >= 2) return true
  const spec = (sidecar.value as TierBFigure).spec
  if (spec && typeof spec === 'object' && 'regions' in spec) {
    const regions = (spec as { regions?: unknown }).regions
    if (Array.isArray(regions) && regions.length >= 2) return true
  }
  return false
})

async function startDrill() {
  if (!props.lesson || !lessonBaseName.value || drillBusy.value) return
  drillBusy.value = true
  try {
    const attempt = await api.drillDiagram(props.course, props.lesson, lessonBaseName.value)
    await router.push({ name: 'attempt', params: { id: props.course, aid: attempt.id } })
  } catch (e) {
    reportError(e)
  } finally {
    drillBusy.value = false
  }
}

onBeforeUnmount(() => {
  fetchSeq++
})
</script>

<template>
  <figure class="diagram" :data-kind="diagram?.kind">
    <div v-if="!examMode && variants.length > 1" class="variant-bar noprint">
      <Tabs :value="activeVariantId" @value-change="(v) => v && selectVariant(String(v))">
        <TabsList class="variant-pills" :aria-label="$t('lesson.figure')">
          <span
            v-for="v in variants"
            :key="v.id"
            class="v-pill-wrap"
            :class="{ active: v.id === activeVariantId }"
          >
            <TabsTab :value="v.id" class="v-pill">
              {{ variantLabel(v) }}
            </TabsTab>
            <button
              v-if="v.id !== 'original'"
              type="button"
              class="v-del"
              :aria-label="$t('lesson.deleteVariant')"
              :title="$t('lesson.deleteVariant')"
              data-agent-confirm
              @click.stop="removeVariant(v.id)"
            >
              ×
            </button>
          </span>
        </TabsList>
      </Tabs>
    </div>

    <div class="plate" :class="{ adaptive: isAdaptive }">
      <div
        v-if="hydratedHtml && !failed"
        ref="svgContainerEl"
        class="svg-wrap"
        @mousemove="onSvgPointerOver"
        @mouseleave="onSvgPointerLeave"
      >
        <div class="svg-inner" :class="{ 'hotspot-active': isHotspotActive }" @click="onSvgClick" v-html="hydratedHtml" />
        <div
          v-if="hoveredTerm && !examMode"
          class="glossary-tip"
          :style="{ left: `${hoveredTerm.x}px`, top: `${hoveredTerm.y}px` }"
          role="tooltip"
        >
          <strong class="gt-term">{{ hoveredTerm.term }}</strong>
          <p class="gt-def">{{ hoveredTerm.def }}</p>
        </div>
      </div>

      <button
        v-else-if="!failed && assetUrls.svg"
        type="button"
        class="zoom"
        :aria-label="$t('lesson.zoomDiagram', { name: alt })"
        @click="zoom"
      >
        <img :src="assetUrls.svg" :alt="alt" loading="lazy" @error="failed = true" />
      </button>

      <p v-else class="missing">{{ $t('lesson.diagramMissing', { name: rawSrc }) }}</p>

      <div v-if="!failed && assetUrls.svg" class="plate-actions noprint">
        <button
          v-if="canDrill"
          type="button"
          class="act-btn"
          :disabled="drillBusy"
          :aria-label="$t('lesson.drillDiagram')"
          :title="$t('lesson.drillDiagram')"
          @click="startDrill"
        >
          <Icon name="check" />
          <span class="act-lbl">{{ drillBusy ? $t('lesson.drillStarting') : $t('lesson.drillDiagram') }}</span>
        </button>

        <UPopover v-if="!examMode && lesson" v-model:open="redrawOpen">
          <button
            type="button"
            class="act-btn"
            :aria-label="$t('lesson.redraw')"
            :title="$t('lesson.redrawTitle')"
          >
            <Icon name="refresh" />
            <span class="act-lbl">{{ $t('lesson.redraw') }}</span>
          </button>
          <template #content>
            <div class="redraw-pop">
              <p class="rp-title">{{ $t('lesson.redrawTitle') }}</p>
              <div class="rp-presets">
                <UButton
                  v-for="p in PRESETS"
                  :key="p"
                  size="xs"
                  variant="soft"
                  color="neutral"
                  block
                  :loading="redrawBusy && !customMode"
                  @click="submitRedraw(p)"
                >
                  {{ $t(`lesson.redrawPreset.${p}`) }}
                </UButton>
              </div>
              <form v-if="customMode" class="rp-custom" @submit.prevent="submitRedraw('custom')">
                <UTextarea
                  v-model="customNote"
                  :rows="2"
                  autoresize
                  class="w-full"
                  :placeholder="$t('lesson.redrawCustomPh')"
                />
                <UButton
                  type="submit"
                  size="xs"
                  color="primary"
                  :loading="redrawBusy"
                  :disabled="!customNote.trim()"
                >
                  {{ $t('lesson.redrawSubmit') }}
                </UButton>
              </form>
            </div>
          </template>
        </UPopover>

        <button
          type="button"
          class="act-btn"
          :aria-label="$t('lesson.zoomDiagram', { name: alt })"
          @click="zoom"
        >
          <Icon name="zoom" />
        </button>
      </div>
    </div>

    <figcaption v-if="captionText">
      <span class="fig-label">{{ $t('lesson.figure') }}</span> {{ captionText }}
    </figcaption>
    <p v-if="credits.length" class="credits">
      <template v-for="(cr, i) in credits" :key="cr.asset + i">
        <span v-if="i > 0"> · </span>
        <a v-if="cr.url" :href="cr.url" target="_blank" rel="noopener">{{ cr.author || cr.asset }}</a>
        <span v-else>{{ cr.author || cr.asset }}</span>
        <span v-if="cr.license"> ({{ cr.license }})</span>
      </template>
    </p>

    <ImageLightbox
      v-model:open="zoomed"
      :src="assetUrls.svg"
      :alt="alt"
      :svg-html="hydratedHtml || undefined"
      :adaptive="isAdaptive"
    />
  </figure>
</template>

<style scoped>
.diagram { margin: 0; }
.variant-bar {
  display: flex;
  justify-content: flex-end;
  margin-bottom: 6px;
}
.variant-pills {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 2px;
  border-radius: var(--radius);
  background: var(--surface-2);
  border: 1px solid var(--rule);
}
.v-pill-wrap {
  display: inline-flex;
  align-items: center;
  border-radius: var(--radius-s);
}
.v-pill-wrap.active {
  background: var(--surface);
  box-shadow: 0 1px 2px rgb(0 0 0 / 8%);
}
.v-pill {
  border: 0;
  background: transparent;
  padding: 3px 8px;
  font: 500 var(--fs-xs) var(--sans);
  color: var(--muted);
  cursor: pointer;
}
.v-pill-wrap.active .v-pill {
  color: var(--ink);
}
.v-del {
  border: 0;
  background: transparent;
  padding: 0 5px 0 0;
  font: 600 var(--fs-xs) var(--sans);
  color: var(--muted);
  cursor: pointer;
  line-height: 1;
}
.v-del:hover { color: var(--bad); }

.plate {
  position: relative;
  background: var(--figure-bg);
  border: 1px solid var(--figure-rule);
  border-radius: var(--radius-s);
  padding: 14px;
}
.plate.adaptive {
  background: var(--surface);
  border-color: var(--rule);
}
.svg-wrap {
  position: relative;
  width: 100%;
}
.svg-inner {
  cursor: zoom-in;
  display: flex;
  justify-content: center;
}
.svg-inner :deep(svg) {
  display: block;
  max-height: 520px;
  width: auto;
  max-width: 100%;
  height: auto;
}
.svg-inner.hotspot-active {
  cursor: default;
}
.svg-inner :deep(.carrel-diag-highlight) {
  filter: drop-shadow(0 0 6px var(--diag-accent, #2563eb));
  stroke: var(--diag-accent, #2563eb);
  stroke-width: 2.5px;
}
.svg-inner :deep(.carrel-hotspot-target) {
  cursor: pointer;
  transition: opacity 0.12s ease, filter 0.12s ease;
}
.svg-inner :deep(.carrel-hotspot-target:hover) {
  filter: drop-shadow(0 0 5px var(--diag-accent, #2563eb));
  stroke: var(--diag-accent, #2563eb);
  stroke-width: 2px;
}
.svg-inner :deep(.carrel-hotspot-selected) {
  filter: drop-shadow(0 0 6px var(--diag-accent, #2563eb));
  stroke: var(--diag-accent, #2563eb);
  stroke-width: 2.6px;
  fill: var(--diag-accent-soft, #eff6ff);
}
.svg-inner :deep(.carrel-hotspot-correct) {
  filter: drop-shadow(0 0 6px var(--diag-ok, #15803d));
  stroke: var(--diag-ok, #15803d);
  stroke-width: 2.8px;
  fill: var(--diag-ok-soft, #ecf8f0);
}
.svg-inner :deep(.carrel-hotspot-wrong) {
  filter: drop-shadow(0 0 6px var(--diag-bad, #b91c1c));
  stroke: var(--diag-bad, #b91c1c);
  stroke-width: 2.8px;
  fill: var(--diag-bad-soft, #fdf0f0);
}
.svg-inner :deep([data-term]) {
  cursor: help;
}
.glossary-tip {
  position: absolute;
  transform: translateY(-100%);
  width: 230px;
  padding: 8px 10px;
  border-radius: var(--radius);
  background: var(--surface);
  border: 1px solid var(--rule-strong);
  box-shadow: var(--shadow-pop);
  z-index: 10;
  pointer-events: none;
}
.gt-term {
  display: block;
  font: 600 var(--fs-xs) var(--sans);
  color: var(--ink);
  margin-bottom: 2px;
}
.gt-def {
  margin: 0;
  font: 400 var(--fs-xs)/1.4 var(--sans);
  color: var(--ink-2);
}

.zoom { position: relative; display: block; width: 100%; padding: 0; border: 0; background: none; cursor: zoom-in; }
.zoom img { display: block; margin: 0 auto; max-height: 520px; width: auto; max-width: 100%; }

.plate-actions {
  position: absolute;
  right: 8px;
  bottom: 8px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  opacity: 0;
  transition: opacity var(--t-fast);
}
.plate:hover .plate-actions,
.plate:focus-within .plate-actions {
  opacity: 1;
}
.act-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 7px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-s);
  background: color-mix(in srgb, var(--surface) 90%, transparent);
  color: var(--ink-2);
  font: 500 var(--fs-xs) var(--sans);
  cursor: pointer;
}
.act-btn:hover {
  color: var(--ink);
  border-color: var(--rule-strong);
}
.act-btn .ico { width: 14px; height: 14px; }

.redraw-pop {
  width: 220px;
  padding: 10px;
  display: grid;
  gap: 8px;
}
.rp-title {
  margin: 0;
  font: 600 var(--fs-xs) var(--sans);
  color: var(--ink);
}
.rp-presets {
  display: grid;
  gap: 4px;
}
.rp-custom {
  display: grid;
  gap: 6px;
  padding-top: 4px;
  border-top: 1px solid var(--rule);
}

.missing { margin: 0; padding: 30px 10px; text-align: center; color: var(--muted); font: var(--fs-sm) var(--sans); }
figcaption { margin-top: 8px; font: italic 400 .95rem/1.45 var(--serif); color: var(--muted); text-align: center; }
.fig-label { font: 600 var(--fs-sm) var(--sans); font-style: normal; margin-right: 4px; }
.credits {
  margin: 4px 0 0;
  font: 400 var(--fs-xs)/1.35 var(--sans);
  color: var(--muted);
  text-align: center;
}
.credits a { color: inherit; text-decoration: underline; }

@media print {
  .noprint { display: none !important; }
  .plate, .plate.adaptive {
    background: #ffffff !important;
    border-color: #d4d4d8 !important;
  }
}
</style>
