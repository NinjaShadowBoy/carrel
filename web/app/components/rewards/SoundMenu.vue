<script setup lang="ts">
import { useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { app, onDevice, saveSettings } from '~/stores/app'
import { reportError } from '~/stores/toasts'
import { cue, playing, setVolume, startMusic, stopMusic, supported, volume } from '~/lib/rewards/audio'

const { t } = useI18n()
const id = useId()
async function toggleEffects(enabled: boolean) {
  try {
    const saved = saveSettings({ study_sounds: enabled })
    if (enabled) cue('hello')
    await saved
  } catch (e) {
    reportError(e, t('settings.saveFailed'))
  }
}
</script>

<template>
  <UPopover v-if="supported" :content="{ align: 'end', sideOffset: 6 }">
    <UButton square variant="ghost" :color="playing ? 'primary' : 'neutral'"
      :icon="playing ? 'i-lucide-audio-lines' : 'i-lucide-music-2'"
      :title="$t('rewards.audio')" :aria-label="$t('rewards.audio')" />
    <template #content>
      <div class="sound-menu">
        <div v-if="!onDevice()" class="row">
          <label :for="id">{{ $t('rewards.effects') }}</label>
          <USwitch :id="id" :model-value="app.info?.settings.study_sounds === true" @update:model-value="toggleEffects" />
        </div>
        <div class="row">
          <span>{{ $t('rewards.music') }}</span>
          <UButton square size="sm" color="primary" :icon="playing ? 'i-lucide-square' : 'i-lucide-play'"
            :aria-label="$t(playing ? 'rewards.stop' : 'rewards.play')" @click="playing ? stopMusic() : startMusic()" />
        </div>
        <USlider :model-value="volume" :min="1" :max="100" :aria-label="$t('rewards.volume')" @update:model-value="v => typeof v === 'number' && setVolume(v)" />
      </div>
    </template>
  </UPopover>
</template>

<style scoped>
.sound-menu { padding: 18px; width: min(250px, 85vw); display: grid; gap: 16px; }
.row { display: flex; align-items: center; justify-content: space-between; gap: 8px; font: 550 var(--fs-sm) var(--sans); color: var(--ink); }
</style>
