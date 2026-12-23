<script setup lang="ts">
import { useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { app, onDevice, saveSettings } from '~/stores/app'
import { reportError } from '~/stores/toasts'
import { cue, failed, playing, selectTrack, track, tracks, setVolume, startMusic, stopMusic, supported, volume } from '~/lib/rewards/audio'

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
    <UButton class="sound-toggle justify-center" square variant="ghost" :color="playing ? 'primary' : 'neutral'"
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
          <UButton class="sound-play justify-center" square size="sm" color="primary" :icon="playing ? 'i-lucide-square' : 'i-lucide-play'"
            :aria-label="$t(playing ? 'rewards.stop' : 'rewards.play')" @click="playing ? stopMusic() : startMusic()" />
        </div>
        <USelect :model-value="track" :items="tracks.map(value => ({ value, label: t(`rewards.${value}`) }))" :aria-label="t('rewards.music')" class="w-full" @update:model-value="selectTrack" />
        <p v-if="failed" role="alert">{{ t('rewards.failed') }}</p>
        <USlider :model-value="volume" :min="1" :max="100" :aria-label="$t('rewards.volume')" @update:model-value="v => typeof v === 'number' && setVolume(v)" />
        <small v-if="track === 'piano' || track === 'ambient'">
          <a :href="'https://incompetech.com/music/royalty-free/index.html?isrc=' + (track === 'piano' ? 'USUAN1100163' : 'USUAN1100393')" target="_blank" rel="noopener noreferrer">{{ track === 'piano' ? 'Meditation Impromptu 01' : 'Fluidscape' }}</a>
          · Kevin MacLeod · <a href="https://creativecommons.org/licenses/by/4.0/" target="_blank" rel="noopener noreferrer">CC BY 4.0</a> · {{ t('rewards.edited') }}
        </small>
      </div>
    </template>
  </UPopover>
</template>

<style scoped>
.sound-play, .sound-toggle { padding: 0; align-items: center; justify-content: center; width: 36px; height: 36px; flex: none; }
.sound-menu small { color: var(--muted); line-height: 1.5; }
.sound-menu { padding: 18px; width: min(290px, 88vw); display: grid; gap: 16px; }
.row { display: flex; align-items: center; justify-content: space-between; gap: 8px; font: 550 var(--fs-sm) var(--sans); color: var(--ink); }
</style>
