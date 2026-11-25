<script setup lang="ts">
definePageMeta({ name: 'welcome' })
// First run: language first, so every next step reads in it; then the
// library; then the AI (free models in one click, and the one question
// about commands when Claude Code does the work).
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import AgentCommandsChoice from '~/components/AgentCommandsChoice.vue'
import AiSetupCard from '~/components/AiSetupCard.vue'
import ProviderIcon from '~/components/ProviderIcon.vue'
import LibrarySetup from '~/components/LibrarySetup.vue'
import type { UiLang } from '../i18n'
import { app, saveSettings } from '~/stores/app'
import { needsSetup } from '~/stores/aiSetup'
import { applyAccent } from '~/lib/color'
import { reportError } from '~/stores/toasts'

const router = useRouter()
applyAccent(null)

type Step = 'lang' | 'library' | 'ai'
const step = ref<Step>('lang')
const steps: Step[] = ['lang', 'library', 'ai']

async function pickLang(l: UiLang) {
  try {
    await saveSettings({ ui_lang: l })
    step.value = 'library'
  } catch (e) {
    reportError(e)
  }
}

const provider = computed(() => app.info?.providers.find((p) => p.id === app.info?.settings.provider))
// Only Claude Code checks each command; the other CLIs run them freely.
const askCommands = computed(() => app.info?.settings.provider === 'claude' && !!provider.value?.available)
</script>

<template>
  <div class="page mid welcome">
    <ol class="dots" :aria-label="$t('welcome.progress')">
      <li v-for="(s, i) in steps" :key="s" :class="{ on: s === step, done: steps.indexOf(step) > i }" :aria-current="s === step ? 'step' : undefined">
        <span class="sr-only">{{ i + 1 }}</span>
      </li>
    </ol>

    <!-- 1. language, shown in both: nothing else is readable before it -->
    <section v-if="step === 'lang'" class="lang" aria-labelledby="lang-h">
      <h1 id="lang-h">Bienvenue · Welcome</h1>
      <p class="lede">Choisissez votre langue · Choose your language</p>
      <div class="langs">
        <button type="button" class="lang-btn" lang="fr" @click="pickLang('fr')">
          <span class="big">Français</span>
          <span class="small muted">L’application et vos cours en français</span>
        </button>
        <button type="button" class="lang-btn" lang="en" @click="pickLang('en')">
          <span class="big">English</span>
          <span class="small muted">The app and your courses in English</span>
        </button>
      </div>
      <p class="small muted">Modifiable plus tard dans les réglages · You can change it later in Settings</p>
    </section>

    <!-- 2. library -->
    <section v-else-if="step === 'library'" aria-labelledby="lib-h">
      <h1 id="lib-h">{{ $t('picker.welcome') }}</h1>
      <p class="lede">{{ $t('picker.explain') }}</p>
      <LibrarySetup @opened="step = 'ai'" />
      <p class="back"><UButton variant="ghost" size="xs" icon="i-lucide-arrow-left" @click="step = 'lang'">{{ $t('common.previous') }}</UButton></p>
    </section>

    <!-- 3. AI -->
    <section v-else aria-labelledby="ai-h">
      <h1 id="ai-h">{{ $t('welcome.aiTitle') }}</h1>
      <p class="lede">{{ $t('welcome.aiLead') }}</p>
      <AiSetupCard v-if="needsSetup" />
      <p v-else-if="provider" class="ready"><UIcon name="i-lucide-circle-check" class="ok" /> <ProviderIcon :provider="provider.id" :size="18" /> {{ $t('welcome.aiReady', { name: provider.name }) }}</p>
      <AgentCommandsChoice v-if="askCommands && !app.info?.settings.agent_commands" />
      <AgentCommandsChoice v-else-if="askCommands" variant="inline" />
      <div class="finish">
        <UButton color="primary" size="lg" icon="i-lucide-plus" @click="router.push('/new')">{{ $t('welcome.firstCourse') }}</UButton>
        <UButton variant="ghost" @click="router.push('/')">{{ $t('welcome.toLibrary') }}</UButton>
      </div>
    </section>
  </div>
</template>

<style scoped>
.welcome h1 { margin: 10px 0 8px; }
.lede { margin: 0 0 24px; }
.dots { display: flex; gap: 8px; list-style: none; padding: 0; margin: 18px 0 8px; }
.dots li { width: 28px; height: 4px; border-radius: 2px; background: var(--rule-strong); }
.dots li.done { background: var(--primary-line); }
.dots li.on { background: var(--primary); }
.langs { display: grid; gap: 14px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); margin: 0 0 18px; }
.lang-btn {
  display: grid; gap: 6px; padding: 22px 20px; text-align: left; cursor: pointer;
  border: 1px solid var(--rule-strong); border-radius: var(--radius-l); background: var(--surface); color: var(--ink);
}
.lang-btn:hover, .lang-btn:focus-visible { border-color: var(--primary); background: var(--primary-soft); }
.lang-btn .big { font: 600 1.4rem var(--serif); }
.back { margin-top: 18px; }
.ready { display: flex; align-items: center; gap: 8px; margin: 0 0 18px; }
.ready .ok { color: var(--ok); width: 18px; height: 18px; }
.finish { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 26px; }
</style>
