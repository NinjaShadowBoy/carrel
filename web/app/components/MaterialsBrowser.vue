<script setup lang="ts">
// Browse a course folder (GET /courses/:id/materials) as an expandable
// @ui-sdk/vue/tree. With `selectable`, files and folders carry tri-state
// checkboxes; the emitted selection is a list of file paths relative to course.
import { computed, h, onMounted, ref, watch, type FunctionalComponent } from 'vue'
import {
  Tree,
  TreeGroup,
  TreeItem,
  TreeItemCheckbox,
  TreeItemIndicator,
  TreeItemLabel,
  type TreeItemState,
} from '@ui-sdk/vue/tree'
import { api } from '../api/client'
import type { MaterialsListing } from '../api/types'

type MaterialEntry = MaterialsListing['entries'][number]

const props = withDefaults(defineProps<{ course: string; selectable?: boolean; modelValue?: string[] }>(), {
  selectable: false,
  modelValue: () => [],
})
const emit = defineEmits<{ 'update:modelValue': [v: string[]]; pick: [path: string, dir: boolean] }>()

interface MaterialNode {
  value: string
  name: string
  dir: boolean
  size: number
  ext: string
}

const rootListing = ref<MaterialsListing | null>(null)
const rootNodes = ref<MaterialNode[]>([])
const loadedChildren = ref<Record<string, MaterialNode[]>>({})
const expanded = ref<string[]>([])
const error = ref<string | null>(null)

const joinRel = (base: string, name: string) =>
  base ? `${base.replace(/[\\/]+$/, '')}/${name}` : name

function toNodes(base: string, entries: MaterialEntry[]): MaterialNode[] {
  const sorted = [...entries].sort((a, b) =>
    a.dir === b.dir ? a.name.localeCompare(b.name) : a.dir ? -1 : 1,
  )
  return sorted.map((e) => ({
    value: joinRel(base, e.name),
    name: e.name,
    dir: e.dir,
    size: e.size,
    ext: e.ext,
  }))
}

const fmtSize = (n: number) =>
  n > 1e6 ? `${(n / 1e6).toFixed(1)} MB` : n > 1e3 ? `${Math.round(n / 1e3)} kB` : `${n} B`

async function loadRoot() {
  try {
    const data = await api.materials(props.course, '')
    rootListing.value = data
    rootNodes.value = toNodes(data.path, data.entries)
    loadedChildren.value = {}
    expanded.value = []
    error.value = null
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

async function loadChildren(value: string) {
  const data = await api.materials(props.course, value)
  loadedChildren.value = {
    ...loadedChildren.value,
    [value]: toNodes(data.path, data.entries),
  }
}

const dirPaths = computed(() => {
  const set = new Set<string>()
  const walk = (nodes: MaterialNode[]) => {
    for (const n of nodes) {
      if (n.dir) {
        set.add(n.value)
        const kids = loadedChildren.value[n.value]
        if (kids) walk(kids)
      }
    }
  }
  walk(rootNodes.value)
  return set
})

function onCheckedChange(next: string[]) {
  // Keep only file paths (leaf strategy already reports leaves, guard unloaded dirs).
  emit(
    'update:modelValue',
    next.filter((p) => !dirPaths.value.has(p)),
  )
}

function onAction(value: string) {
  if (props.selectable || dirPaths.value.has(value)) return
  emit('pick', value, false)
}

const svgAttrs = {
  viewBox: '0 0 24 24',
  fill: 'none',
  stroke: 'currentColor',
  'stroke-width': '2',
  'stroke-linecap': 'round',
  'stroke-linejoin': 'round',
  'aria-hidden': 'true',
}
const ChevronSvg = () =>
  h('svg', { ...svgAttrs, class: 'mb-chev' }, [h('path', { d: 'm9 18 6-6-6-6' })])
const FolderSvg = () =>
  h('svg', { ...svgAttrs, class: 'mb-ico' }, [
    h('path', {
      d: 'M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z',
    }),
  ])
const CheckSvg = (indeterminate: boolean) =>
  h(
    'svg',
    { ...svgAttrs, class: 'mb-chk-svg' },
    indeterminate
      ? [h('path', { d: 'M5 12h14' })]
      : [h('path', { d: 'M20 6 9 17l-5-5' })],
  )

const MaterialNodes: FunctionalComponent<{
  nodes: MaterialNode[]
  loaded: Record<string, MaterialNode[]>
  selectable: boolean
}> = ({ nodes, loaded, selectable }) =>
  nodes.map((node) => {
    const kids = node.dir ? loaded[node.value] : undefined
    return h(
      TreeItem,
      {
        key: node.value,
        value: node.value,
        label: node.name,
        branch: node.dir,
        class: 'mb-item',
      },
      () => [
        h(TreeItemLabel, { class: 'mb-row' }, () => [
          node.dir
            ? h(
                TreeItemIndicator,
                { class: 'mb-ind' },
                {
                  default: ({ state }: { state: TreeItemState }) =>
                    state.loading
                      ? h('span', { class: 'spin mb-spin', 'aria-hidden': 'true' })
                      : ChevronSvg(),
                },
              )
            : h('span', { class: 'mb-ind-spacer', 'aria-hidden': 'true' }),
          selectable
            ? h(
                TreeItemCheckbox,
                { class: 'mb-chk' },
                {
                  default: ({ state }: { state: TreeItemState }) =>
                    state.checked === true
                      ? CheckSvg(false)
                      : state.checked === 'indeterminate'
                        ? CheckSvg(true)
                        : null,
                },
              )
            : null,
          node.dir
            ? FolderSvg()
            : h('span', { class: 'ext mono' }, node.ext.replace('.', '') || '·'),
          h('span', { class: 'nm', title: node.value }, node.name),
          !node.dir ? h('span', { class: 'small muted num mb-size' }, fmtSize(node.size)) : null,
        ]),
        kids && kids.length > 0
          ? h(TreeGroup, { class: 'mb-group' }, () =>
              h(MaterialNodes, { nodes: kids, loaded, selectable }),
            )
          : null,
      ],
    )
  })

watch(() => props.course, loadRoot)
onMounted(loadRoot)
</script>

<template>
  <div class="mb">
    <div class="mb-bar">
      <UIcon name="i-lucide-folder-tree" class="size-3.5 text-muted shrink-0" aria-hidden="true" />
      <span class="mono small path">/{{ rootListing?.path ?? '' }}</span>
    </div>
    <p v-if="error" class="small mb-err" role="alert">{{ error }}</p>
    <div class="mb-scroll">
      <p v-if="rootListing && !rootNodes.length" class="small muted none">{{ $t('picker.empty') }}</p>
      <Tree
        v-else-if="rootNodes.length"
        :expanded="expanded"
        :checkable="selectable"
        :checked="selectable ? modelValue : undefined"
        check-strategy="leaf"
        :mode="selectable ? 'none' : 'single'"
        :load-children="loadChildren"
        :aria-label="$t('files.title')"
        class="mb-tree"
        @expanded-change="(v) => (expanded = v)"
        @checked-change="onCheckedChange"
        @action="onAction"
      >
        <MaterialNodes :nodes="rootNodes" :loaded="loadedChildren" :selectable="selectable" />
      </Tree>
    </div>
  </div>
</template>

<style scoped>
.mb { border: 1px solid var(--rule-strong); border-radius: var(--radius); background: var(--surface); overflow: hidden; }
.mb-bar { display: flex; align-items: center; gap: 8px; padding: 6px 10px; background: var(--surface-2); border-bottom: 1px solid var(--rule); }
.path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.mb-err { color: var(--bad); margin: 0; padding: 8px 12px; }
.mb-scroll { max-height: 280px; overflow-y: auto; padding: 4px 0; }
.none { margin: 0; padding: 8px 12px; }
.mb-tree { display: block; outline: none; }
.mb-tree :deep(.mb-item) { outline: none; }
.mb-tree :deep(.mb-row) {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 5px 12px;
  padding-inline-start: calc(10px + (var(--tree-level, 1) - 1) * 18px);
  color: var(--ink);
  font-size: var(--fs-sm);
  cursor: pointer;
  user-select: none;
  transition: background-color var(--t-fast);
}
.mb-tree :deep(.mb-row:hover) { background: var(--primary-soft); }
.mb-tree :deep(.mb-item:focus-visible > .mb-row) {
  outline: 2px solid var(--primary);
  outline-offset: -2px;
  border-radius: 4px;
}
.mb-tree :deep(.mb-ind) {
  display: inline-grid;
  place-items: center;
  width: 16px;
  height: 16px;
  color: var(--muted);
  flex: none;
}
.mb-tree :deep(.mb-ind-spacer) { width: 16px; height: 16px; flex: none; }
.mb-tree :deep(.mb-chev) { width: 14px; height: 14px; transition: transform var(--t-fast) var(--ease); }
.mb-tree :deep(.mb-ind[data-expanded] .mb-chev) { transform: rotate(90deg); }
.mb-tree :deep(.mb-spin) { width: 12px; height: 12px; color: var(--primary); }
.mb-tree :deep(.mb-ico) { width: 15px; height: 15px; color: var(--muted); flex: none; }
.mb-tree :deep(.mb-chk) {
  display: inline-grid;
  place-items: center;
  width: 16px;
  height: 16px;
  border-radius: 4px;
  border: 1px solid var(--rule-strong);
  background: var(--bg);
  color: var(--primary-ink);
  flex: none;
  transition: background-color var(--t-fast), border-color var(--t-fast);
}
.mb-tree :deep(.mb-chk[data-checked]),
.mb-tree :deep(.mb-chk[data-indeterminate]) {
  border-color: var(--primary);
  background: var(--primary);
}
.mb-tree :deep(.mb-chk-svg) { width: 11px; height: 11px; stroke-width: 2.8; }
.mb-tree :deep(.nm) { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.mb-tree :deep(.ext) { font-size: 10px; color: var(--muted); width: 28px; flex: none; }
.mb-tree :deep(.mb-size) { flex: none; }
@media (pointer: coarse) {
  .mb-tree :deep(.mb-row) { min-height: 38px; }
}
</style>
