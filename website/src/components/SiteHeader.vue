<script setup>
import { onMounted, ref } from 'vue'
import { DISCORD, KOFI, REPO } from '../data'
import CupIcon from './CupIcon.vue'
import DiscordIcon from './DiscordIcon.vue'

// Off the first page, its sections are a page away.
const { home = true } = defineProps({ home: { type: Boolean, default: true } })
const to = (h) => (home || !h.startsWith('#') ? h : `/${h}`)
const links = [['Showcase', '#showcase'], ['Projects', '#projects'], ['Gallery', '#gallery'], ['Features', '#features'], ['Controls', '#controls'], ['Plugins', '/plugins/']]
const dark = ref(false)
onMounted(() => {
  const set = document.documentElement.dataset.theme
  dark.value = set ? set === 'mendy-dark' : matchMedia('(prefers-color-scheme: dark)').matches
})
function flip() {
  dark.value = !dark.value
  const t = dark.value ? 'mendy-dark' : 'mendy'
  document.documentElement.dataset.theme = t
  try {
    localStorage.setItem('theme', t)
  } catch {}
}
</script>

<template>
  <header class="sticky top-0 z-40 border-b border-base-300 bg-base-100">
    <div class="wrap flex h-14 items-center sm:gap-1">
      <a :href="home ? '#main' : '/'" class="mr-auto flex items-center" :aria-label="home ? 'Mendy CAD, to the top' : 'Mendy CAD, the first page'">
        <span class="logo" />
      </a>
      <nav class="hidden lg:flex" aria-label="Sections">
        <a v-for="[t, h] in links" :key="h" :href="to(h)" :aria-current="!home && h === '/plugins/' ? 'page' : null" class="btn btn-ghost btn-sm font-medium aria-[current=page]:underline aria-[current=page]:decoration-primary aria-[current=page]:decoration-2 aria-[current=page]:underline-offset-8">{{ t }}</a>
      </nav>
      <a :href="REPO" class="btn btn-ghost btn-sm hidden font-medium sm:inline-flex">GitHub</a>
      <a :href="DISCORD" target="_blank" rel="noopener" class="btn btn-ghost btn-sm font-medium max-sm:px-2" aria-label="Discord"><DiscordIcon /><span class="hidden lg:inline">Discord</span></a>
      <a :href="KOFI" target="_blank" rel="noopener" class="btn btn-ghost btn-sm font-medium max-sm:px-2"><CupIcon /><span class="hidden sm:inline">Support</span></a>
      <button type="button" class="btn btn-square btn-ghost btn-sm" :aria-label="dark ? 'Use light colors' : 'Use dark colors'" @click="flip">
        <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><circle cx="10" cy="10" r="6.5" fill="none" stroke="currentColor" stroke-width="1.6" /><path d="M10 3.5a6.5 6.5 0 0 1 0 13z" fill="currentColor" /></svg>
      </button>
      <a :href="to('#download')" class="btn btn-primary btn-sm ml-1 max-sm:px-2">Download</a>
    </div>
  </header>
</template>

<style scoped>
/* The banner is a mask, so that it has the color of the text. */
.logo {
  width: clamp(6rem, 30vw, 9.5rem);
  height: 1.9rem;
  background: currentColor;
  mask: url(/banner.png) left center / contain no-repeat;
}
</style>
