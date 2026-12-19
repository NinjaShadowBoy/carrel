<script setup lang="ts">
definePageMeta({ name: 'attempt', bare: true })
// Dispatches an attempt to its screen, like v1 attemptView:
// not started -> start; in progress -> runner or paper sheet; otherwise review.
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import ExamPaper from '~/components/exam/ExamPaper.vue'
import ExamReview from '~/components/exam/ExamReview.vue'
import ExamRunner from '~/components/exam/ExamRunner.vue'
import ExamStart from '~/components/exam/ExamStart.vue'
import { api } from '~/api/client'
import type { Attempt } from '~/api/types'
import { useCourse } from '~/stores/course'
import { onChanged, onJob } from '~/stores/jobs'
import { useUiStore } from '~/stores/ui'

const route = useRoute()
const ctx = useCourse()
const uiStore = useUiStore()
const id = computed(() => ctx.id.value)
const aid = computed(() => String(route.params.aid))
const a = ref<Attempt | null>(null)
const error = ref<string | null>(null)

watch(
  () => a.value?.status,
  (status) => {
    uiStore.activeExamInProgress = status === 'in_progress'
  },
  { immediate: true },
)
onBeforeUnmount(() => {
  uiStore.activeExamInProgress = false
})

async function load() {
  try {
    a.value = await api.attempt(id.value, aid.value)
    error.value = null
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}
watch(aid, () => {
  a.value = null
  void load()
}, { immediate: true })

onChanged((e) => {
  if (e.course === id.value && e.what === 'exam' && a.value?.status !== 'in_progress') void load()
})
onJob((j, prev) => {
  if (j.type === 'exam.grade' && j.course === id.value && j.params?.attempt === aid.value && prev?.status !== j.status) void load()
})

const view = computed(() => {
  const x = a.value
  if (!x) return null
  if (x.status !== 'in_progress') return 'review'
  if (!x.started) return 'start'
  return x.mode === 'paper' ? 'paper' : 'runner'
})
function set(x: Attempt) {
  a.value = x
}
</script>

<template>
  <div class="page mid attempt">
    <UAlert v-if="error && !a" color="error" icon="i-lucide-circle-alert" class="my-3.5" role="alert" :description="error" />
    <div v-else-if="!a" class="space-y-4" aria-busy="true">
      <USkeleton class="h-10 w-1/2" />
      <USkeleton class="h-48 w-full rounded-[10px]" />
    </div>
    <ExamStart v-else-if="view === 'start'" :attempt="a" @update="set" />
    <ExamRunner v-else-if="view === 'runner'" :key="a.id" :attempt="a" @update="set" />
    <ExamPaper v-else-if="view === 'paper'" :attempt="a" @update="set" />
    <ExamReview v-else :attempt="a" @update="set" @reload="load" />
  </div>
</template>
