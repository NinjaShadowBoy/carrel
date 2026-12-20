<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import CarrelMarkdown from '../CarrelMarkdown.vue'
import Icon from '../Icon.vue'
import ThinkingState from '../ui/ThinkingState.vue'
import PromptBar from '../ui/PromptBar.vue'
import { api } from '../../api/client'
import type { Thread } from '../../api/types'
import { isActive, jobList } from '../../stores/jobs'
import { reportError } from '../../stores/toasts'
import { fmtRelative } from '../../lib/format'

const props = defineProps<{
  thread: Thread
  course: string
  lesson: string
  active?: boolean
  showQuote?: boolean
  note?: string
  collapsible?: boolean
  expanded?: boolean
}>()
const emit = defineEmits<{ replied: [thread: Thread]; edit: [text: string]; remove: []; activate: []; toggle: [] }>()
const { t } = useI18n()
const draft = ref('')
const sending = ref(false)
const replyOpen = ref(false)
const editing = ref(false)
const editDraft = ref('')

const firstLearnerText = computed(() => props.thread.messages.find((m) => m.role === 'learner')?.text ?? '')

function startEdit() {
  editDraft.value = firstLearnerText.value
  editing.value = true
}
function saveEdit() {
  const next = editDraft.value.trim()
  if (!next) return
  emit('edit', next)
  editing.value = false
}

const isOpen = computed(() => !props.collapsible || Boolean(props.expanded))
const preview = computed(() => {
  const firstLearner = props.thread.messages.find((m) => m.role === 'learner')?.text?.trim()
  const firstTutor = props.thread.messages.find((m) => m.role === 'tutor')?.text?.trim()
  const raw = firstLearner || firstTutor || props.thread.anchor?.quote || t(`threads.kind.${props.thread.kind}`)
  // Strip lightweight markdown syntax for a clean 1-line summary.
  return raw.replace(/[#*_`>\[\]]+/g, '').replace(/\s+/g, ' ').trim()
})
const replyCount = computed(() => Math.floor(props.thread.messages.length / 2))

const job = computed(() => {
  const own = jobList.value.filter(
    (j) => j.type === 'thread.answer' && j.course === props.course && j.params?.thread === props.thread.id,
  )
  return own.find(isActive) ?? own[0]
})
const thinking = computed(() => props.thread.status === 'pending')

async function send() {
  const text = draft.value.trim()
  if (!text || sending.value) return
  sending.value = true
  try {
    const up = await api.replyThread(props.course, props.lesson, props.thread.id, text)
    emit('replied', up)
    draft.value = ''
    replyOpen.value = false
  } catch (e) {
    reportError(e)
  } finally {
    sending.value = false
  }
}
function remove() {
  emit('remove')
}
</script>

<template>
  <article
    class="thread"
    :class="[thread.status, { active, collapsed: !isOpen }]"
    :data-thread-card="thread.id"
    tabindex="-1"
    :aria-label="t(`threads.kind.${thread.kind}`)"
    @mouseenter="emit('activate')"
    @focusin="emit('activate')"
  >
    <header class="th-head" :class="{ clickable: collapsible }" @click="collapsible && emit('toggle')">
      <button
        v-if="collapsible"
        type="button"
        class="th-toggle"
        :aria-expanded="isOpen"
        :aria-label="isOpen ? t('threads.collapse') : t('threads.expand')"
        @click.stop="emit('toggle')"
      >
        <Icon class="kind-ico" :name="thread.kind === 'ask' ? 'ask' : thread.kind" />
        <span v-if="!isOpen" class="preview">{{ preview }}</span>
        <span v-else class="kind-label">{{ t(`threads.kind.${thread.kind}`) }}</span>
        <span v-if="!isOpen && replyCount > 1" class="turn-pill">{{ replyCount }}</span>
        <span v-if="!isOpen && thinking" class="dot-pending" aria-hidden="true"></span>
      </button>
      <span v-else class="kind"><Icon :name="thread.kind === 'ask' ? 'ask' : thread.kind" /> {{ t(`threads.kind.${thread.kind}`) }}</span>
      <span v-if="isOpen" class="small muted when">{{ fmtRelative(thread.created) }}</span>
      <UButton
        v-if="isOpen && !thinking && firstLearnerText && !editing"
        class="del"
        icon="i-lucide-pencil"
        variant="ghost"
        size="xs"
        square
        :aria-label="t('lifecycle.editThread')"
        :title="t('lifecycle.editThread')"
        @click.stop="startEdit"
      />
      <UButton
        v-if="isOpen"
        class="del"
        icon="i-lucide-trash-2"
        variant="ghost"
        size="xs"
        square
        :aria-label="t('threads.delete')"
        :title="t('threads.delete')"
        @click.stop="remove"
      />
      <Icon v-if="collapsible" class="chev" :class="{ open: isOpen }" name="down" aria-hidden="true" />
    </header>

    <template v-if="isOpen">
      <blockquote v-if="showQuote && thread.anchor" class="quote">{{ thread.anchor.quote }}</blockquote>
      <p v-if="note" class="small muted note">{{ note }}</p>

      <form v-if="editing" class="mt-2 space-y-2" @submit.prevent="saveEdit">
        <UTextarea v-model="editDraft" :rows="2" class="w-full" autofocus />
        <div class="flex items-center gap-1.5">
          <UButton type="submit" size="xs" color="primary" :disabled="!editDraft.trim()">{{ t('lifecycle.save') }}</UButton>
          <UButton type="button" size="xs" variant="ghost" @click="editing = false">{{ t('lifecycle.cancel') }}</UButton>
        </div>
      </form>

      <ol class="msgs">
        <li v-for="(m, i) in thread.messages" :key="i" :class="m.role">
          <p v-if="m.role === 'learner'" class="learner-text">{{ m.text }}</p>
          <CarrelMarkdown v-else :source="m.text" :course="course" :lesson="lesson" :lang="thread.lang" compact />
        </li>
      </ol>

      <ThinkingState v-if="thinking" class="mt-2" :job="job" :label="job && job.status === 'queued' ? t('threads.queued') : t('threads.thinking')" />
      <p v-if="thread.status === 'error'" class="err small" role="alert">
        {{ thread.error || t('threads.error') }}
      </p>

      <template v-if="!thinking">
        <div v-if="replyOpen" class="reply">
          <label class="sr-only" :for="`r-${thread.id}`">{{ t('threads.followUp') }}</label>
          <PromptBar
            :id="`r-${thread.id}`"
            v-model="draft"
            size="sm"
            :rows="1"
            autofocus
            :disabled="sending"
            :placeholder="t('threads.followUpPh')"
            :send-label="t('threads.send')"
            @submit="send"
            @cancel="replyOpen = false"
          />
          <UButton class="-ms-2 mt-1" size="xs" variant="ghost" @click="replyOpen = false">{{ t('common.cancel') }}</UButton>
        </div>
        <UButton v-else class="-ms-2 mt-1.5" size="xs" variant="ghost" @click="replyOpen = true">
          {{ thread.status === 'error' ? t('threads.retry') : t('threads.followUp') }}
        </UButton>
      </template>
    </template>
  </article>
</template>

<style scoped>
.thread {
  font-family: var(--sans);
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 11px;
  padding: 11px 13px 13px;
  min-width: 0; max-width: 100%; /* a wide answer table scrolls inside, never widens the card */
  box-shadow: var(--shadow-xs);
  transition: border-color var(--t-fast) var(--ease), background-color var(--t-fast) var(--ease), box-shadow var(--t) var(--ease);
  outline: none;
}
.thread.collapsed {
  padding: 6px 10px;
  border-radius: 9px;
  box-shadow: none;
  background: color-mix(in srgb, var(--surface) 82%, var(--surface-2));
}
.thread.collapsed:hover {
  border-color: var(--primary-line);
  background: var(--surface);
  box-shadow: var(--shadow-xs);
}
.thread.active { border-color: var(--primary-line); box-shadow: var(--shadow-s); }
.thread.pending { border-color: color-mix(in srgb, var(--highlight-active) 70%, var(--rule)); }
.thread.error { border-color: color-mix(in srgb, var(--bad) 45%, var(--rule)); }
.th-head { display: flex; align-items: center; gap: 6px; min-height: 26px; }
.th-head.clickable { cursor: pointer; }
.th-toggle {
  flex: 1;
  min-width: 0;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  font: 500 var(--fs-sm) var(--sans);
  text-align: left;
  cursor: pointer;
}
.th-toggle:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; border-radius: 4px; }
.kind-ico { width: 15px; height: 15px; flex-shrink: 0; color: var(--primary); }
.kind-label { color: var(--muted); white-space: nowrap; }
.preview {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--ink-2);
  font-weight: 450;
  font-size: var(--fs-sm);
}
.turn-pill {
  flex-shrink: 0;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--surface-2);
  color: var(--muted);
  font-size: 11px;
  line-height: 18px;
  font-variant-numeric: tabular-nums;
}
.dot-pending {
  flex-shrink: 0;
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: var(--primary);
  animation: pulse 1.2s ease-in-out infinite;
}
.chev {
  width: 14px;
  height: 14px;
  flex-shrink: 0;
  color: var(--muted);
  transition: transform 180ms var(--ease);
}
.chev.open { transform: rotate(180deg); }
.kind { display: inline-flex; align-items: center; gap: 6px; font: 500 var(--fs-sm) var(--sans); color: var(--muted); flex: 1; min-width: 0; }
.kind .ico { width: 15px; height: 15px; color: var(--primary); flex-shrink: 0; }
.when { white-space: nowrap; flex-shrink: 0; font-size: var(--fs-xs); }
.th-head .del { opacity: 0; transition: opacity var(--t-fast); }
.thread:hover .th-head .del, .thread:focus-within .th-head .del { opacity: 1; }
@media (hover: none) { .th-head .del { opacity: 1; } }
.quote { margin: 6px 0 4px; padding: 0 0 0 10px; border-left: 2px solid var(--highlight-active); font-size: var(--fs-sm); line-height: 1.45; color: var(--muted); display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
.note { margin: 4px 0; }
.msgs { list-style: none; margin: 8px 0 0; padding: 0; display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; }
/* the learner's message: Beautiful UI chat bubble, right-aligned */
.msgs .learner { display: flex; justify-content: flex-end; padding-left: 24px; }
.learner-text { margin: 0; padding: 6px 12px; border-radius: 12px; background: var(--surface-2); font-size: 13px; line-height: 1.4; color: var(--ink); white-space: pre-wrap; overflow-wrap: anywhere; }
.learner + .tutor { padding-top: 2px; }
.msgs .tutor :deep(.prose) { font-size: .9375rem; }
.err { color: var(--bad); margin: 8px 0 0; }
.reply { margin-top: 10px; }
@media (prefers-reduced-motion: reduce) {
  .chev, .dot-pending { transition: none; animation: none; }
}
</style>
