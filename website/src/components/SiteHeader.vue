<script setup>
import { onMounted, ref } from 'vue'
import { KOFI, REPO } from '../data'
import CupIcon from './CupIcon.vue'

const links = [['Showcase', '#showcase'], ['Projects', '#projects'], ['Gallery', '#gallery'], ['Kernel', '#kernel'], ['Features', '#features'], ['Controls', '#controls']]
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
    <div class="wrap flex h-14 items-center gap-1">
      <a href="#main" class="mr-auto flex items-center" aria-label="Mendy CAD, to the top">
        <span class="logo" />
      </a>
      <nav class="hidden md:flex" aria-label="Sections">
        <a v-for="[t, h] in links" :key="h" :href="h" class="btn btn-ghost btn-sm font-medium">{{ t }}</a>
      </nav>
      <a :href="REPO" class="btn btn-ghost btn-sm hidden font-medium sm:inline-flex">GitHub</a>
      <a :href="KOFI" target="_blank" rel="noopener" class="btn btn-ghost btn-sm font-medium"><CupIcon /><span class="hidden sm:inline">Support</span></a>
      <button type="button" class="btn btn-square btn-ghost btn-sm" :aria-label="dark ? 'Use light colors' : 'Use dark colors'" @click="flip">
        <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><circle cx="10" cy="10" r="6.5" fill="none" stroke="currentColor" stroke-width="1.6" /><path d="M10 3.5a6.5 6.5 0 0 1 0 13z" fill="currentColor" /></svg>
      </button>
      <a href="#download" class="btn btn-primary btn-sm ml-1">Download</a>
    </div>
  </header>
</template>

<style scoped>
/* The banner is a mask, so that it has the color of the text. */
.logo {
  width: 9.5rem;
  height: 1.9rem;
  background: currentColor;
  mask: url(/banner.png) left center / contain no-repeat;
}
</style>
