<script setup>
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'

const props = defineProps({ id: { type: String, required: true }, label: { type: String, required: true }, eager: Boolean, width: { type: Number, default: 1280 }, height: { type: Number, default: 720 } })
const el = ref()
const still = matchMedia('(prefers-reduced-motion: reduce)').matches
const paused = ref(true)
let seen = null
let byHand = false
let visible = false

const play = () => el.value?.play().catch(() => {})
function toggle() {
  if (!el.value) return
  byHand = !el.value.paused
  el.value.paused ? play() : el.value.pause()
}
onMounted(() => {
  // Plays only while it can be seen.
  seen = new IntersectionObserver(([e]) => {
    visible = e.isIntersecting
    if (!visible) el.value?.pause()
    else if (!still && !byHand) play()
  }, { threshold: 0.25 })
  seen.observe(el.value)
})
onBeforeUnmount(() => seen?.disconnect())
watch(() => props.id, () => {
  byHand = false
  if (visible && !still) requestAnimationFrame(play)
}, { flush: 'post' })
</script>

<template>
  <div class="frame relative">
    <video ref="el" :src="`/media/${id}.mp4`" :poster="`/media/${id}.webp`" :aria-label="label" :preload="eager ? 'auto' : 'none'" muted loop playsinline :width="width" :height="height" class="block h-auto w-full" :style="{ aspectRatio: `${width} / ${height}` }" @play="paused = false" @pause="paused = true" />
    <button type="button" class="btn btn-square btn-neutral btn-sm absolute right-2 bottom-2" :aria-label="paused ? 'Play the video' : 'Pause the video'" @click="toggle">
      <svg v-if="paused" viewBox="0 0 16 16" width="14" height="14" fill="currentColor" aria-hidden="true"><path d="M4 2.5v11l9-5.5z" /></svg>
      <svg v-else viewBox="0 0 16 16" width="14" height="14" fill="currentColor" aria-hidden="true"><path d="M3.5 2.5h3v11h-3zM9.5 2.5h3v11h-3z" /></svg>
    </button>
  </div>
</template>
