<script setup>
import { computed, ref } from 'vue'
import { clips } from '../data'
import ClipVideo from './ClipVideo.vue'

const at = ref(0)
const clip = computed(() => clips[at.value])
const tabs = ref([])
function key(e) {
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key]
  if (!step) return
  e.preventDefault()
  at.value = (at.value + step + clips.length) % clips.length
  tabs.value[at.value]?.focus()
}
// Little pictures in the manner of a feature tree.
const icons = {
  sketch: 'M2 13h12M4 11 12 3l2 2-8 8H4z',
  extrude: 'M2 13h12v-4H2zM8 8V1M5.5 3.5 8 1l2.5 2.5',
  indent: 'M1 6h4v6h6V6h4M7 1h2v8H7z',
  assembly: 'M1 9h7v6H1zM8 1h7v6H8zM8 9V7',
  motion: 'M1 3h14v10H1zM6.5 5.5v5l4-2.5z',
  looks: 'M8 1.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13M5 6a3 3 0 0 1 3-2',
  drawing: 'M3 1h7l3 3v11H3zM10 1v3h3M5.5 8h5M5.5 11h5',
}
</script>

<template>
  <section id="showcase" class="wrap py-14 lg:py-20">
    <h2 class="h2">From a sketch to a drawing</h2>
    <p class="mt-3 max-w-[60ch] text-lg">Pick a step in the tree. Every clip was recorded in the program itself.</p>
    <div class="mt-8 grid gap-4 lg:grid-cols-[17rem_minmax(0,1fr)] lg:gap-6">
      <div role="tablist" aria-label="Steps" class="tree" @keydown="key">
        <button v-for="(c, i) in clips" :id="`tab-${c.id}`" :key="c.id" :ref="(b) => (tabs[i] = b)" type="button" role="tab" :aria-selected="i === at" aria-controls="panel" :tabindex="i === at ? 0 : -1" class="row" :class="{ on: i === at }" @click="at = i">
          <svg viewBox="0 0 16 16" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" aria-hidden="true"><path :d="icons[c.id]" /></svg>
          {{ c.row }}
        </button>
        <div class="bar hidden lg:block" aria-hidden="true" />
      </div>
      <div id="panel" role="tabpanel" :aria-labelledby="`tab-${clip.id}`">
        <ClipVideo :id="clip.id" :label="`${clip.title}: a short recording`" />
        <div class="mt-4 grid gap-1 md:grid-cols-[minmax(0,2fr)_minmax(0,3fr)] md:gap-6">
          <h3 class="text-2xl">{{ clip.title }}</h3>
          <p class="leading-relaxed">{{ clip.text }}</p>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.tree {
  border: 1px solid var(--color-base-300);
  border-radius: 0.25rem;
  padding: 0.5rem;
  align-self: start;
}
.row {
  display: flex;
  width: 100%;
  align-items: center;
  gap: 0.6rem;
  border-radius: 0.125rem;
  padding: 0.6rem;
  text-align: left;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
}
.row:hover {
  background: var(--color-base-200);
}
.row.on {
  background: var(--color-secondary);
  color: var(--color-secondary-content);
}
/* The rollback bar that ends a feature tree. */
.bar {
  height: 4px;
  margin: 0.4rem 0.2rem 0.1rem;
  border-radius: 2px;
  background: var(--color-secondary);
}
@media (max-width: 1023px) {
  .tree {
    display: flex;
    overflow-x: auto;
    padding: 0.25rem;
  }
  .row {
    width: auto;
  }
}
</style>
