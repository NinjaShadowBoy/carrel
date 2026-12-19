<script setup lang="ts">
// Lazy-loaded slide-over assistant drawer (0 kB added to entryJsGzip, 0 v-html).
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useAppStore } from '~/stores/app'
import { useChatStore } from '~/stores/chat'
import { useJobsStore } from '~/stores/jobs'
import { useLibraryStore } from '~/stores/library'
import { useUiStore } from '~/stores/ui'
import { isInActiveExam, type ActionContext } from '~/lib/actions'
import { buildProactiveChips } from '~/lib/proactiveContext'
import { reportError } from '~/stores/toasts'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const appStore = useAppStore()
const libStore = useLibraryStore()
const jobsStore = useJobsStore()
const uiStore = useUiStore()
const chatStore = useChatStore()

const draft = ref('')
const listEl = ref<HTMLElement | null>(null)
const inputEl = ref<HTMLTextAreaElement | null>(null)

const activeCourseId = computed(() => (typeof route.params.id === 'string' ? route.params.id : null))
const actionCtx = computed<ActionContext>(() => ({
  router,
  routeName: route.name,
  activeCourseId: activeCourseId.value,
  activeExamInProgress: uiStore.activeExamInProgress,
}))

const examGuardOn = computed(() => isInActiveExam(actionCtx.value))

const chips = computed(() =>
  buildProactiveChips({
    courses: libStore.cards,
    jobs: jobsStore.jobList,
    activeCourseId: activeCourseId.value,
    lang: appStore.info?.settings.ui_lang ?? 'en',
  }),
)

const open = computed({
  get: () => uiStore.assistantOpen,
  set: (v: boolean) => {
    uiStore.assistantOpen = v
  },
})

watch(
  () => [uiStore.assistantOpen, uiStore.assistantPrefill] as const,
  async ([isOpen, prefill]) => {
    if (!isOpen) return
    if (prefill) {
      draft.value = prefill
      uiStore.assistantPrefill = ''
    }
    await nextTick()
    inputEl.value?.focus()
    scrollToBottom()
  },
  { immediate: true },
)

watch(
  () => chatStore.visibleMessages.map((m) => `${m.id}:${m.content.length}`).join('|'),
  () => scrollToBottom(),
)

function scrollToBottom() {
  void nextTick(() => {
    if (listEl.value) listEl.value.scrollTop = listEl.value.scrollHeight
  })
}

async function submit(text?: string) {
  const prompt = (text ?? draft.value).trim()
  if (!prompt || chatStore.streaming) return
  if (!text) draft.value = ''
  await chatStore.sendMessage(prompt, actionCtx.value)
}

function onKeydown(ev: KeyboardEvent) {
  if (ev.key === 'Enter' && !ev.shiftKey) {
    ev.preventDefault()
    void submit()
  }
}

async function handleUndo(logId: string) {
  try {
    await chatStore.runUndo(logId)
  } catch (e) {
    reportError(e)
  }
}

async function approve(proposalId: string) {
  await chatStore.approveProposal(proposalId, actionCtx.value)
}

function cancel(proposalId: string) {
  chatStore.cancelProposal(proposalId)
}

function formatArgs(args: Record<string, unknown>): string {
  try {
    const raw = JSON.stringify(args)
    return raw.length > 140 ? `${raw.slice(0, 140)}…` : raw
  } catch {
    return ''
  }
}
</script>

<template>
  <Transition name="assistant-fade">
    <div v-if="open" class="assistant-backdrop noprint" @click.self="open = false">
      <aside class="assistant-drawer" role="dialog" aria-modal="true" :aria-label="t('assistant.title')">
        <header class="asst-head">
          <div class="asst-title-group">
            <span class="asst-mark" aria-hidden="true">
              <UIcon name="i-lucide-sparkles" class="size-4" />
            </span>
            <div class="min-w-0">
              <h2 class="asst-title">{{ t('assistant.title') }}</h2>
              <p class="asst-sub">{{ t('assistant.ephemeralHint') }}</p>
            </div>
          </div>
          <div class="asst-head-actions">
            <UButton
              v-if="chatStore.visibleMessages.length"
              variant="ghost"
              color="neutral"
              size="xs"
              icon="i-lucide-trash-2"
              :title="t('assistant.clear')"
              :aria-label="t('assistant.clear')"
              @click="chatStore.clearChat()"
            >
              {{ t('assistant.clear') }}
            </UButton>
            <UButton
              variant="ghost"
              color="neutral"
              size="xs"
              square
              icon="i-lucide-x"
              :aria-label="t('common.close')"
              @click="open = false"
            />
          </div>
        </header>

        <div v-if="examGuardOn" class="asst-guard" role="status">
          <UIcon name="i-lucide-shield-alert" class="size-4 shrink-0" aria-hidden="true" />
          <span>{{ t('assistant.examGuard') }}</span>
        </div>

        <div ref="listEl" class="asst-body">
          <section v-if="!chatStore.visibleMessages.length" class="asst-empty">
            <p class="asst-empty-lead">{{ t('assistant.welcome') }}</p>
            <div v-if="chips.length" class="asst-chips">
              <button
                v-for="chip in chips"
                :key="chip.id"
                type="button"
                class="asst-chip"
                @click="submit(chip.prompt)"
              >
                <UIcon :name="chip.icon" class="size-3.5 shrink-0 text-primary" aria-hidden="true" />
                <span class="truncate">{{ chip.label }}</span>
              </button>
            </div>
          </section>

          <template v-else>
            <article
              v-for="msg in chatStore.visibleMessages"
              :key="msg.id"
              class="asst-msg"
              :class="`is-${msg.role}`"
            >
              <div v-if="msg.content" class="asst-bubble">{{ msg.content }}</div>

              <div v-if="msg.toolLogs?.length" class="asst-logs">
                <div v-for="log in msg.toolLogs" :key="log.id" class="asst-log-pill" :class="{ 'is-err': !log.ok }">
                  <UIcon
                    :name="log.ok ? 'i-lucide-check-circle-2' : 'i-lucide-circle-x'"
                    class="size-3.5 shrink-0"
                    aria-hidden="true"
                  />
                  <span class="mono">{{ log.name }}</span>
                  <span v-if="log.summary" class="asst-log-summary">{{ log.summary }}</span>
                  <span v-else-if="log.error" class="asst-log-summary">{{ log.error }}</span>
                  <button
                    v-if="log.canUndo && !log.undone && chatStore.canUndo(log.id)"
                    type="button"
                    class="asst-undo-btn"
                    @click="handleUndo(log.id)"
                  >
                    {{ t('assistant.undo') }}
                  </button>
                  <span v-else-if="log.undone" class="asst-undone">{{ t('assistant.undone') }}</span>
                </div>
              </div>

              <section
                v-if="msg.proposal"
                class="asst-proposal"
                :class="{
                  'is-danger': msg.proposal.steps.some((s) => s.meta.danger),
                  'is-resolved': msg.proposal.status !== 'pending',
                }"
              >
                <header class="asst-prop-head">
                  <UIcon
                    :name="msg.proposal.steps.some((s) => s.meta.danger) ? 'i-lucide-alert-octagon' : 'i-lucide-shield-check'"
                    class="size-4 shrink-0"
                    aria-hidden="true"
                  />
                  <span>{{ t('assistant.proposalTitle') }}</span>
                  <span v-if="msg.proposal.status !== 'pending'" class="asst-prop-state">
                    {{ msg.proposal.status === 'approved' ? t('assistant.approved') : t('assistant.cancelled') }}
                  </span>
                </header>
                <ul class="asst-prop-steps">
                  <li v-for="step in msg.proposal.steps" :key="step.id" class="asst-prop-step">
                    <label class="asst-step-label">
                      <input
                        v-model="step.selected"
                        type="checkbox"
                        :disabled="msg.proposal.status !== 'pending'"
                      />
                      <span class="min-w-0 flex-1">
                        <span class="asst-step-name" :class="{ 'is-danger': step.meta.danger }">
                          {{ step.meta.title }}
                        </span>
                        <span v-if="step.meta.detail" class="asst-step-detail">{{ step.meta.detail }}</span>
                        <span v-if="step.meta.providerMeta" class="asst-step-meta mono">
                          {{ step.meta.providerMeta }}
                        </span>
                        <span v-else-if="formatArgs(step.arguments)" class="asst-step-meta mono">
                          {{ formatArgs(step.arguments) }}
                        </span>
                      </span>
                    </label>
                  </li>
                </ul>
                <div v-if="msg.proposal.status === 'pending'" class="asst-prop-actions">
                  <UButton
                    size="xs"
                    :color="msg.proposal.steps.some((s) => s.meta.danger) ? 'error' : 'primary'"
                    variant="solid"
                    :disabled="!msg.proposal.steps.some((s) => s.selected) || chatStore.streaming"
                    @click="approve(msg.proposal.id)"
                  >
                    {{ t('assistant.approve') }}
                  </UButton>
                  <UButton size="xs" variant="ghost" color="neutral" @click="cancel(msg.proposal.id)">
                    {{ t('assistant.cancel') }}
                  </UButton>
                </div>
              </section>
            </article>

            <div v-if="chatStore.streaming" class="asst-typing" role="status">
              <span class="spin" style="width: 12px; height: 12px" aria-hidden="true"></span>
              <span>{{ t('assistant.thinking') }}</span>
            </div>
          </template>

          <UAlert
            v-if="chatStore.error"
            color="error"
            icon="i-lucide-circle-alert"
            :description="chatStore.error"
            class="mt-2"
          />
        </div>

        <footer class="asst-foot">
          <div v-if="chatStore.visibleMessages.length && chips.length && !chatStore.streaming" class="asst-mini-chips">
            <button
              v-for="chip in chips.slice(0, 2)"
              :key="chip.id"
              type="button"
              class="asst-mini-chip"
              @click="submit(chip.prompt)"
            >
              {{ chip.label }}
            </button>
          </div>
          <form class="asst-form" @submit.prevent="submit()">
            <textarea
              ref="inputEl"
              v-model="draft"
              class="asst-input"
              rows="2"
              :placeholder="t('assistant.placeholder')"
              :aria-label="t('assistant.placeholder')"
              @keydown="onKeydown"
            />
            <div class="asst-send-col">
              <UButton
                v-if="chatStore.streaming"
                type="button"
                size="sm"
                color="error"
                variant="soft"
                icon="i-lucide-square"
                :aria-label="t('assistant.stop')"
                @click="chatStore.stop()"
              />
              <UButton
                v-else
                type="submit"
                size="sm"
                color="primary"
                variant="solid"
                icon="i-lucide-send"
                :disabled="!draft.trim()"
                :aria-label="t('assistant.send')"
              />
            </div>
          </form>
        </footer>
      </aside>
    </div>
  </Transition>
</template>

<style scoped>
.assistant-backdrop {
  position: fixed;
  inset: 0;
  z-index: 880;
  display: flex;
  justify-content: flex-end;
  background: var(--scrim);
  backdrop-filter: blur(2px);
  -webkit-backdrop-filter: blur(2px);
}
.assistant-drawer {
  display: flex;
  flex-direction: column;
  width: min(440px, 100vw);
  height: 100vh;
  height: 100dvh;
  background: var(--surface);
  color: var(--ink);
  border-left: 1px solid var(--rule-strong);
  box-shadow: var(--shadow-pop);
}
.asst-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 12px 14px;
  border-bottom: 1px solid var(--rule);
}
.asst-title-group { display: flex; align-items: center; gap: 10px; min-width: 0; }
.asst-mark {
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  border-radius: 8px;
  background: var(--primary-soft);
  color: var(--primary);
  flex: none;
}
.asst-title { margin: 0; font: 600 0.95rem/1.2 var(--sans); color: var(--ink); }
.asst-sub { margin: 2px 0 0; font-size: 11.5px; color: var(--muted); }
.asst-head-actions { display: flex; align-items: center; gap: 4px; flex: none; }
.asst-guard {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 14px;
  background: var(--warn-soft);
  color: var(--warn);
  font-size: var(--fs-xs);
  border-bottom: 1px solid var(--rule);
}
.asst-body {
  flex: 1;
  overflow-y: auto;
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.asst-empty { margin: auto 0; display: grid; gap: 12px; }
.asst-empty-lead { margin: 0; font-size: var(--fs-ui); color: var(--ink-2); }
.asst-chips { display: grid; gap: 8px; }
.asst-chip {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px 12px;
  border-radius: 9px;
  border: 1px solid var(--rule);
  background: var(--surface-2);
  color: var(--ink);
  font-size: var(--fs-sm);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--t-fast), background-color var(--t-fast);
}
.asst-chip:hover { border-color: var(--primary-line); background: var(--primary-soft); }
.asst-msg { display: flex; flex-direction: column; gap: 6px; }
.asst-msg.is-user { align-items: flex-end; }
.asst-msg.is-assistant { align-items: flex-start; }
.asst-bubble {
  max-width: 92%;
  padding: 9px 12px;
  border-radius: 10px;
  font-size: var(--fs-ui);
  line-height: 1.5;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.asst-msg.is-user .asst-bubble { background: var(--primary-soft); color: var(--ink); border: 1px solid var(--primary-line); }
.asst-msg.is-assistant .asst-bubble { background: var(--surface-2); color: var(--ink); border: 1px solid var(--rule); }
.asst-logs { display: flex; flex-wrap: wrap; gap: 6px; width: 100%; }
.asst-log-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 8px;
  border-radius: 999px;
  border: 1px solid var(--rule);
  background: var(--surface-2);
  color: var(--ink-2);
  font-size: 11.5px;
}
.asst-log-pill.is-err { background: var(--bad-soft); color: var(--bad); border-color: color-mix(in srgb, var(--bad) 30%, var(--rule)); }
.asst-log-summary { color: var(--muted); max-width: 180px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.asst-undo-btn {
  margin-left: 2px;
  padding: 1px 6px;
  border-radius: 999px;
  border: 1px solid var(--primary-line);
  background: var(--surface);
  color: var(--primary);
  font: 600 11px/1.3 var(--sans);
  cursor: pointer;
}
.asst-undone { font-size: 11px; color: var(--muted); font-style: italic; }
.asst-proposal {
  width: 100%;
  border: 1px solid var(--primary-line);
  border-radius: 10px;
  background: var(--surface);
  padding: 10px 12px;
  display: grid;
  gap: 8px;
}
.asst-proposal.is-danger { border-color: color-mix(in srgb, var(--bad) 45%, var(--rule)); background: var(--bad-soft); }
.asst-proposal.is-resolved { opacity: 0.78; }
.asst-prop-head {
  display: flex;
  align-items: center;
  gap: 7px;
  font: 600 var(--fs-sm)/1.2 var(--sans);
  color: var(--ink);
}
.asst-proposal.is-danger .asst-prop-head { color: var(--bad); }
.asst-prop-state { margin-left: auto; font-size: 11px; color: var(--muted); font-weight: 500; }
.asst-prop-steps { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
.asst-step-label { display: flex; align-items: flex-start; gap: 8px; cursor: pointer; }
.asst-step-label input { margin-top: 3px; }
.asst-step-name { display: block; font: 600 var(--fs-sm)/1.3 var(--sans); color: var(--ink); }
.asst-step-name.is-danger { color: var(--bad); }
.asst-step-detail { display: block; font-size: 12px; color: var(--ink-2); }
.asst-step-meta { display: block; font-size: 11px; color: var(--muted); overflow-wrap: anywhere; }
.asst-prop-actions { display: flex; align-items: center; gap: 8px; padding-top: 2px; }
.asst-typing { display: inline-flex; align-items: center; gap: 8px; font-size: var(--fs-sm); color: var(--muted); }
.asst-foot {
  border-top: 1px solid var(--rule);
  padding: 10px 14px 14px;
  background: var(--surface);
  display: grid;
  gap: 8px;
}
.asst-mini-chips { display: flex; flex-wrap: wrap; gap: 6px; }
.asst-mini-chip {
  padding: 3px 9px;
  border-radius: 999px;
  border: 1px solid var(--rule);
  background: var(--surface-2);
  color: var(--ink-2);
  font-size: 11.5px;
  cursor: pointer;
}
.asst-mini-chip:hover { border-color: var(--primary-line); color: var(--primary); }
.asst-form { display: flex; align-items: flex-end; gap: 8px; }
.asst-input {
  flex: 1;
  min-width: 0;
  resize: none;
  padding: 8px 10px;
  border-radius: 9px;
  border: 1px solid var(--rule-strong);
  background: var(--bg);
  color: var(--ink);
  font: 400 var(--fs-ui)/1.4 var(--sans);
  outline: none;
}
.asst-input:focus { border-color: var(--primary); }
.asst-send-col { flex: none; }
.assistant-fade-enter-active,
.assistant-fade-leave-active { transition: opacity 160ms var(--ease); }
.assistant-fade-enter-from,
.assistant-fade-leave-to { opacity: 0; }
@media (prefers-reduced-motion: reduce) {
  .assistant-fade-enter-active, .assistant-fade-leave-active { transition: none; }
}
</style>
