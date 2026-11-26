<script setup lang="ts">
// Expandable filesystem folder tree over GET /fs/dirs using @ui-sdk/vue/tree.
// Supports lazy-loaded subdirectories, keyboard tree navigation (Arrow keys,
// Home/End, typeahead), and jumping directly via the path bar or "Up" button.
import { computed, h, onMounted, ref, type FunctionalComponent } from 'vue'
import {
  Tree,
  TreeGroup,
  TreeItem,
  TreeItemIndicator,
  TreeItemLabel,
  type TreeItemState,
} from '@ui-sdk/vue/tree'
import { api } from '../api/client'
import type { DirListing } from '../api/types'
import { isAbsPath, joinPath } from '../lib/paths'

const props = defineProps<{ start?: string }>()
const emit = defineEmits<{ change: [path: string]; listing: [l: DirListing] }>()

interface FolderNode {
  value: string
  label: string
  fullPath: string
}

const listing = ref<DirListing | null>(null)
const rootNodes = ref<FolderNode[]>([])
const loadedChildren = ref<Record<string, FolderNode[]>>({})
const listingCache = new Map<string, DirListing>()
const selected = ref<string | null>(null)
const expanded = ref<string[]>([])
const loading = ref(false)
const error = ref<string | null>(null)
const typed = ref('')

const isAbs = isAbsPath
const labelOf = (d: string) => {
  if (!isAbs(d)) return d
  const parts = d.split(/[\\/]/).filter(Boolean)
  return /^[a-z]:[\\/]?$/i.test(d) ? d : (parts[parts.length - 1] ?? d)
}

function toNodes(basePath: string, dirs: string[]): FolderNode[] {
  return dirs.map((d) => {
    const full = joinPath(basePath, d)
    return {
      value: full,
      label: labelOf(d),
      fullPath: !basePath ? d : '',
    }
  })
}

async function fetchDir(path: string): Promise<DirListing> {
  const data = await api.dirs(path)
  listingCache.set(data.path, data)
  return data
}

async function open(path: string) {
  loading.value = true
  error.value = null
  try {
    const data = await fetchDir(path)
    listing.value = data
    typed.value = data.path
    rootNodes.value = toNodes(data.path, data.dirs)
    loadedChildren.value = {}
    expanded.value = []
    selected.value = null
    emit('change', data.path)
    emit('listing', data)
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  } finally {
    loading.value = false
  }
}

async function loadChildren(value: string) {
  const data = await fetchDir(value)
  const nodes = toNodes(data.path, data.dirs)
  loadedChildren.value = { ...loadedChildren.value, [value]: nodes }
}

async function selectFolder(value: string | string[] | null) {
  const path = Array.isArray(value) ? (value[0] ?? null) : value
  selected.value = path
  if (!path) return
  typed.value = path
  error.value = null
  try {
    const data = listingCache.get(path) ?? (await fetchDir(path))
    emit('change', data.path)
    emit('listing', data)
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

function onAction(value: string) {
  void selectFolder(value)
}

// Chevron, spinner, retry, and folder SVG glyphs kept inline so the tree stays
// zero-network and snappy without dynamic icon lookups per row.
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
  h('svg', { ...svgAttrs, class: 'ft-chev' }, [h('path', { d: 'm9 18 6-6-6-6' })])
const FolderSvg = (isOpen: boolean) =>
  h('svg', { ...svgAttrs, class: 'ft-ico' }, [
    h('path', {
      d: isOpen
        ? 'm6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2'
        : 'M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z',
    }),
  ])

const FolderNodes: FunctionalComponent<{
  nodes: FolderNode[]
  loaded: Record<string, FolderNode[]>
}> = ({ nodes, loaded }) =>
  nodes.map((node) => {
    const kids = loaded[node.value]
    const hasKids = kids === undefined || kids.length > 0
    return h(
      TreeItem,
      {
        key: node.value,
        value: node.value,
        label: node.label,
        branch: hasKids,
        class: 'ft-item',
      },
      () => [
        h(
          TreeItemLabel,
          {
            class: 'ft-row',
            onDblclick: () => {
              void open(node.value)
            },
          },
          {
            default: ({ state }: { state: TreeItemState }) => [
              hasKids
                ? h(
                    TreeItemIndicator,
                    { class: 'ft-ind' },
                    {
                      default: ({ state: indState }: { state: TreeItemState }) =>
                        indState.loading
                          ? h('span', { class: 'spin ft-spin', 'aria-hidden': 'true' })
                          : ChevronSvg(),
                    },
                  )
                : h('span', { class: 'ft-ind-spacer', 'aria-hidden': 'true' }),
              FolderSvg(state.expanded),
              h('span', { class: 'ft-name' }, node.label),
              node.fullPath
                ? h('span', { class: 'ft-full small muted mono' }, node.fullPath)
                : null,
            ],
          },
        ),
        kids && kids.length > 0
          ? h(TreeGroup, { class: 'ft-group' }, () =>
              h(FolderNodes, { nodes: kids, loaded }),
            )
          : null,
      ],
    )
  })

const canGoUp = computed(() => !!listing.value?.path)

onMounted(() => open(props.start ?? ''))
defineExpose({ open })
</script>

<template>
  <div class="picker">
    <form class="pathbar" @submit.prevent="open(typed)">
      <UButton
        variant="ghost"
        icon="i-lucide-folder-up"
        square
        type="button"
        :disabled="!canGoUp"
        :aria-label="$t('picker.up')"
        :title="$t('picker.up')"
        @click="open(listing?.parent ?? '')"
      />
      <label class="sr-only" for="picker-path">{{ $t('picker.path') }}</label>
      <UInput
        id="picker-path"
        v-model="typed"
        class="path-input"
        spellcheck="false"
        autocomplete="off"
        :placeholder="$t('picker.pathPlaceholder')"
      />
      <UButton type="submit" size="xs">{{ $t('picker.go') }}</UButton>
    </form>
    <p v-if="error" class="ft-err small" role="alert">{{ error }}</p>
    <div class="ft-scroll" :aria-busy="loading">
      <p v-if="listing && !rootNodes.length" class="muted small none">{{ $t('picker.empty') }}</p>
      <Tree
        v-else-if="rootNodes.length"
        :value="selected"
        :expanded="expanded"
        :expand-on-press="false"
        :load-children="loadChildren"
        :aria-label="$t('picker.folders')"
        class="ft-tree"
        @value-change="selectFolder"
        @expanded-change="(v) => (expanded = v)"
        @action="onAction"
      >
        <FolderNodes :nodes="rootNodes" :loaded="loadedChildren" />
      </Tree>
    </div>
  </div>
</template>

<style scoped>
.picker {
  border: 1px solid var(--rule-strong);
  border-radius: var(--radius-l);
  background: var(--surface);
  box-shadow: var(--shadow-xs);
  overflow: hidden;
}
.pathbar {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px;
  border-bottom: 1px solid var(--rule);
  background: color-mix(in srgb, var(--surface-2) 70%, var(--surface));
}
.path-input { flex: 1; min-width: 0; }
.path-input :deep(input) { font-family: var(--mono); font-size: var(--fs-sm); }
.ft-err { color: var(--bad); margin: 0; padding: 8px 12px; border-bottom: 1px solid var(--rule); }
.ft-scroll { max-height: 300px; overflow-y: auto; padding: 5px; }
.none { margin: 0; padding: 10px 14px; }
.ft-tree { display: block; outline: none; }
.ft-tree :deep(.ft-item) { outline: none; }
.ft-tree :deep(.ft-row) {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
  padding: 6px 10px;
  padding-inline-start: calc(8px + (var(--tree-level, 1) - 1) * 18px);
  border-radius: 7px;
  color: var(--ink);
  font: 400 var(--fs-sm)/1.35 var(--sans);
  cursor: pointer;
  user-select: none;
  transition: background-color var(--t-fast), color var(--t-fast);
}
.ft-tree :deep(.ft-row:hover) { background: var(--surface-2); }
.ft-tree :deep(.ft-row[data-selected]) {
  background: var(--primary-soft);
  color: var(--ink);
  font-weight: 500;
}
.ft-tree :deep(.ft-item:focus-visible > .ft-row) {
  outline: 2px solid var(--primary);
  outline-offset: -2px;
  border-radius: 7px;
}
.ft-tree :deep(.ft-ind) {
  display: inline-grid;
  place-items: center;
  width: 18px;
  height: 18px;
  border-radius: 4px;
  color: var(--muted);
  flex: none;
}
.ft-tree :deep(.ft-ind:hover) { background: var(--surface-3); color: var(--ink); }
.ft-tree :deep(.ft-ind-spacer) { width: 18px; height: 18px; flex: none; }
.ft-tree :deep(.ft-chev) {
  width: 14px;
  height: 14px;
  transition: transform var(--t-fast) var(--ease);
}
.ft-tree :deep(.ft-ind[data-expanded] .ft-chev) { transform: rotate(90deg); }
.ft-tree :deep(.ft-spin) { width: 12px; height: 12px; color: var(--primary); }
.ft-tree :deep(.ft-ico) { width: 16px; height: 16px; color: var(--muted); flex: none; }
.ft-tree :deep(.ft-row[data-selected] .ft-ico) { color: var(--primary); }
.ft-tree :deep(.ft-name) {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ft-tree :deep(.ft-full) {
  margin-inline-start: auto;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 45%;
}
.ft-tree :deep(.ft-group) {
  overflow: hidden;
}
@media (pointer: coarse) {
  .ft-tree :deep(.ft-row) { min-height: 38px; }
}
</style>
