import { computed } from 'vue'
import { useUiStore, type BarRect } from './ui'

export const mascotBar = computed(() => useUiStore().mascotBar)
export const setMascotBar = (rect: BarRect) => useUiStore().setMascotBar(rect)
