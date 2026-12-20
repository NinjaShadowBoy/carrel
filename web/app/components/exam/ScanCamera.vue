<script setup lang="ts">
// Live camera capture for paper-answer scans, on desktop and mobile.
// Falls back to the native camera/file input when getUserMedia is unavailable
// (no camera, denied permission, or a WebView without media-stream support).
import { onBeforeUnmount, onMounted, ref } from 'vue'

const emit = defineEmits<{ shot: [file: File]; close: [] }>()
const video = ref<HTMLVideoElement | null>(null)
const ready = ref(false)
const failed = ref(false)
const flash = ref(false)
const facing = ref<'environment' | 'user'>('environment')
let stream: MediaStream | null = null
// Bumped on every start/stop so a late getUserMedia promise never leaks a stream.
let session = 0

function stop() {
  session++
  stream?.getTracks().forEach((track) => track.stop())
  stream = null
  if (video.value) video.value.srcObject = null
  ready.value = false
}

async function start() {
  const mine = ++session
  const previous = stream
  stream = null
  previous?.getTracks().forEach((track) => track.stop())
  if (video.value) video.value.srcObject = null
  ready.value = false
  failed.value = false
  if (!navigator.mediaDevices?.getUserMedia) {
    failed.value = true
    return
  }
  try {
    const next = await navigator.mediaDevices.getUserMedia({
      audio: false,
      video: { facingMode: { ideal: facing.value }, width: { ideal: 1920 }, height: { ideal: 1080 } },
    })
    if (mine !== session) {
      next.getTracks().forEach((track) => track.stop())
      return
    }
    stream = next
    if (!video.value) {
      stop()
      return
    }
    video.value.srcObject = next
    await video.value.play()
    ready.value = true
  } catch {
    if (mine === session) failed.value = true
  }
}

function flip() {
  facing.value = facing.value === 'environment' ? 'user' : 'environment'
  void start()
}

function capture() {
  const v = video.value
  if (!v || !ready.value || !v.videoWidth) return
  const canvas = document.createElement('canvas')
  canvas.width = v.videoWidth
  canvas.height = v.videoHeight
  const g = canvas.getContext('2d')
  if (!g) return
  g.drawImage(v, 0, 0)
  canvas.toBlob((blob) => {
    if (!blob) return
    flash.value = true
    setTimeout(() => (flash.value = false), 140)
    emit('shot', new File([blob], `photo-${Date.now()}.jpg`, { type: 'image/jpeg' }))
  }, 'image/jpeg', 0.92)
}

function pick(ev: Event) {
  const input = ev.target as HTMLInputElement
  for (const file of Array.from(input.files ?? [])) {
    if (/^image\//.test(file.type)) emit('shot', file)
  }
  input.value = ''
}

onMounted(() => void start())
onBeforeUnmount(stop)
</script>

<template>
  <section class="camera" :aria-label="$t('exam.cameraTitle')">
    <div class="stage" :class="{ mirror: facing === 'user' }">
      <video ref="video" class="preview" autoplay playsinline muted :aria-label="$t('exam.cameraPreview')"></video>
      <span v-if="flash" class="flash" aria-hidden="true"></span>
      <div v-if="failed" class="fallback" role="alert">
        <p class="m-0">{{ $t('exam.cameraUnavailable') }}</p>
        <label class="pick">
          <UIcon name="i-lucide-camera" />
          <span>{{ $t('exam.takePhoto') }}</span>
          <input type="file" accept="image/*" capture="environment" class="sr-only" @change="pick" />
        </label>
      </div>
    </div>
    <div class="bar">
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-switch-camera"
        :disabled="failed"
        :aria-label="$t('exam.cameraSwitch')"
        @click="flip"
      >
        {{ $t('exam.cameraSwitch') }}
      </UButton>
      <UButton color="primary" variant="solid" size="lg" icon="i-lucide-aperture" :disabled="!ready" @click="capture">
        {{ $t('exam.cameraCapture') }}
      </UButton>
      <UButton color="neutral" variant="ghost" @click="emit('close')">{{ $t('exam.cameraDone') }}</UButton>
    </div>
  </section>
</template>

<style scoped>
.camera { margin: 12px 0; padding: 10px; border: 1px solid var(--rule); border-radius: var(--radius); background: var(--surface-2); }
.stage { position: relative; overflow: hidden; border-radius: 8px; background: #000; aspect-ratio: 4 / 3; }
.preview { display: block; width: 100%; height: 100%; object-fit: cover; }
.stage.mirror .preview { transform: scaleX(-1); }
.flash { position: absolute; inset: 0; background: #fff; animation: shot 140ms ease-out; }
@keyframes shot { from { opacity: 0.9; } to { opacity: 0; } }
.fallback {
  position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center;
  gap: 12px; padding: 18px; text-align: center; background: var(--surface); color: var(--ink);
}
.pick {
  display: inline-flex; align-items: center; gap: 8px; min-height: 44px; padding: 0 14px;
  border-radius: var(--radius); background: var(--primary); color: var(--primary-ink); font-weight: 500; cursor: pointer;
}
.pick:has(input:focus-visible) { outline: 2px solid var(--primary); outline-offset: 2px; }
.bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 8px; margin-top: 10px; }
</style>
