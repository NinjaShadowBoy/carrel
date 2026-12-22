<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { api } from '~/api/client'
import type { Attempt } from '~/api/types'
import { confirmDialog } from '~/stores/confirm'
import { useCourse } from '~/stores/course'
import { reportError } from '~/stores/toasts'

const props = defineProps<{ attempt: Attempt }>()
const emit = defineEmits<{ update: [a: Attempt] }>()
const { t } = useI18n()
const router = useRouter()
const ctx = useCourse()
const busy = ref(false)
const formats = computed(() => Array.from(new Set(props.attempt.items.map(it => t(`exam.format.${it.q.format}`)))).join(' · '))

async function go() {
  busy.value = true
  try {
    emit('update', await api.startAttempt(ctx.id.value, props.attempt.id))
  } catch (e) {
    reportError(e)
  } finally {
    busy.value = false
  }
}
async function drop() {
  if (!(await confirmDialog({ title: t('exam.confirmDiscard'), confirmLabel: t('exam.discard'), danger: true }))) return
  try {
    await api.abandonAttempt(ctx.id.value, props.attempt.id)
    await router.push({ name: 'practice', params: { id: ctx.id.value } })
  } catch (e) {
    reportError(e)
  }
}
</script>

<template>
  <section class="start">
    <h1>{{ $t('exam.startTitle', { n: attempt.items.length, min: attempt.limit_min }) }}</h1>
    <div class="sheet rules">
      <p class="serif">{{ $t('exam.rules1') }}</p>
      <p class="serif">{{ $t('exam.rules2') }}</p>
      <p v-if="attempt.mode === 'paper'" class="serif">{{ $t('exam.rulesPaper') }}</p>
      <p class="small muted">{{ formats }}</p>
      <div class="row">
        <UButton size="lg" color="primary" variant="solid" trailing-icon="i-lucide-arrow-right" :loading="busy" @click="go">{{ $t('exam.start') }}</UButton>
        <UButton variant="ghost" @click="drop">{{ $t('exam.discard') }}</UButton>
      </div>
    </div>
  </section>
</template>

<style scoped>
.start { max-width: 680px; margin: clamp(8px, 7vh, 72px) auto 0; }
.start h1 { margin-bottom: 18px; }
.rules { padding: clamp(18px, 4vw, 32px); border-radius: var(--radius-xl); box-shadow: var(--shadow-s); }
.rules p.serif { font-size: 1.08rem; line-height: 1.6; }
.rules .row { margin-top: 22px; padding-top: 20px; border-top: 1px solid var(--rule); flex-wrap: wrap; }
.rules .row > :first-child { min-height: 44px; padding-inline: 20px; justify-content: center; }
@media (min-width: 640px) { .rules .row { gap: 10px; } }
@media (max-width: 480px) { .rules { padding: 18px 16px; } .rules .row > :first-child { flex: 1 1 100%; } }
</style>
