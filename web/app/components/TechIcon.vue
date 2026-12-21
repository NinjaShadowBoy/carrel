<script setup lang="ts">
// Lightweight technology/language SVG icons served from web/public/tech/*.svg.
// Keeping them in public/ keeps them out of the JS bundle and avoids v-html.
import { computed, ref, watch } from 'vue'

const TECH_ICONS = new Set([
  'bash',
  'c-gcc',
  'cpp',
  'csharp',
  'docker',
  'elixir',
  'go',
  'java-jdk',
  'javascript',
  'kiri',
  'php',
  'podman',
  'postgresql',
  'python',
  'ruby',
  'rust',
  'sql',
  'typescript',
])

const ALIASES: Record<string, string> = {
  py: 'python',
  python3: 'python',
  c: 'c-gcc',
  gcc: 'c-gcc',
  'c++': 'cpp',
  cc: 'cpp',
  cxx: 'cpp',
  'g++': 'cpp',
  rs: 'rust',
  java: 'java-jdk',
  sqlite: 'sql',
  postgres: 'postgresql',
  postgresql: 'postgresql',
  js: 'javascript',
  node: 'javascript',
  nodejs: 'javascript',
  ts: 'typescript',
  golang: 'go',
  sh: 'bash',
  shell: 'bash',
  zsh: 'bash',
  rb: 'ruby',
  cs: 'csharp',
  'c#': 'csharp',
  ex: 'elixir',
  exs: 'elixir',
  php8: 'php',
}

const props = withDefaults(defineProps<{ tech?: string; size?: number }>(), { tech: '', size: 16 })

const failed = ref(false)
watch(() => props.tech, () => { failed.value = false })

const iconSrc = computed(() => {
  if (failed.value) return ''
  const key = props.tech.trim().toLowerCase()
  if (!key) return ''
  const canonical = ALIASES[key] ?? key
  return TECH_ICONS.has(canonical) ? `./tech/${canonical}.svg` : ''
})
</script>

<template>
  <img
    v-if="iconSrc"
    :src="iconSrc"
    class="tech-ico"
    :style="{ width: `${size}px`, height: `${size}px` }"
    loading="lazy"
    decoding="async"
    alt=""
    aria-hidden="true"
    @error="failed = true"
  />
  <UIcon v-else name="i-lucide-code-2" class="tech-ico" :style="{ width: `${size}px`, height: `${size}px` }" aria-hidden="true" />
</template>

<style scoped>
.tech-ico { display: inline-flex; flex: none; align-items: center; justify-content: center; vertical-align: middle; object-fit: contain; }
</style>
