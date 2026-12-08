<script setup>
import { nextTick, ref } from 'vue'
import { projects } from '../data'
import ClipVideo from './ClipVideo.vue'

const big = ref(null)
const dialog = ref()
async function open(s) {
  big.value = s
  await nextTick()
  dialog.value.showModal()
}
</script>

<template>
  <section id="projects" class="border-y border-base-300 bg-base-200">
    <div class="wrap py-14 lg:py-20">
      <h2 class="h2">Made in Mendy CAD</h2>
      <p class="mt-3 max-w-[62ch] text-lg">Two whole projects, from the first sketch to the drawing. Every part keeps its feature tree, so any size can still change.</p>
      <article v-for="(p, i) in projects" :key="p.id" class="mt-12 grid items-start gap-6 lg:grid-cols-[minmax(0,7fr)_minmax(0,5fr)] lg:gap-10">
        <ClipVideo :id="`project-${p.id}`" :label="p.label" :class="{ 'lg:order-last': i % 2 }" />
        <div class="min-w-0">
          <p class="text-sm font-semibold tracking-wide text-accent uppercase">{{ p.kind }}</p>
          <h3 class="mt-1 text-3xl">{{ p.title }}</h3>
          <p class="mt-3 leading-relaxed">{{ p.text }}</p>
          <dl class="mt-4 border-t border-base-300">
            <div v-for="[k, v] in p.facts" :key="k" class="grid grid-cols-[5rem_minmax(0,1fr)] gap-2 border-b border-base-300 py-2">
              <dt class="font-semibold">{{ k }}</dt>
              <dd>{{ v }}</dd>
            </div>
          </dl>
          <div class="mt-4 grid grid-cols-2 gap-3">
            <figure v-for="s in p.shots" :key="s.id">
              <button type="button" class="frame block w-full cursor-zoom-in" :aria-label="`Enlarge: ${p.title}, ${s.title}`" @click="open(s)">
                <img :src="`/media/shot-${s.id}.webp`" :alt="s.alt" loading="lazy" :width="s.w" :height="s.h" class="block aspect-[16/10] w-full object-cover" />
              </button>
              <figcaption class="mt-1 text-sm font-medium">{{ s.title }}</figcaption>
            </figure>
          </div>
        </div>
      </article>
    </div>
    <dialog ref="dialog" class="modal" aria-label="Picture" @close="big = null">
      <div v-if="big" class="modal-box w-full max-w-[min(94vw,96rem)] p-3">
        <img :src="`/media/shot-${big.id}.webp`" :alt="big.alt" :width="big.w" :height="big.h" class="mx-auto block max-h-[80vh] w-auto max-w-full" />
        <div class="mt-3 flex items-center">
          <p class="mr-auto font-medium">{{ big.title }}</p>
          <button type="button" class="btn btn-sm btn-primary" @click="dialog.close()">Close</button>
        </div>
      </div>
      <form method="dialog" class="modal-backdrop"><button tabindex="-1">Close</button></form>
    </dialog>
  </section>
</template>
