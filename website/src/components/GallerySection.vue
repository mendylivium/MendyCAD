<script setup>
import { nextTick, ref } from 'vue'
import { shots } from '../data'

const at = ref(-1)
const dialog = ref()
async function open(i) {
  at.value = i
  await nextTick()
  dialog.value.showModal()
}
const step = (d) => (at.value = (at.value + d + shots.length) % shots.length)
function key(e) {
  if (e.key === 'ArrowRight') step(1)
  if (e.key === 'ArrowLeft') step(-1)
}
</script>

<template>
  <section id="gallery" class="border-y border-base-300 bg-base-200">
    <div class="wrap py-14 lg:py-20">
      <h2 class="h2">What it looks like</h2>
      <div class="mt-8 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <figure v-for="(s, i) in shots" :key="s.id" :class="{ 'lg:col-span-2 lg:row-span-2': i === 0 }">
          <button type="button" class="frame block w-full cursor-zoom-in" :aria-label="`Enlarge: ${s.title}`" @click="open(i)">
            <img :src="`/media/shot-${s.id}.webp`" :alt="s.alt" loading="lazy" width="1600" height="900" class="block w-full" />
          </button>
          <figcaption class="mt-1.5 font-medium">{{ s.title }}</figcaption>
        </figure>
      </div>
    </div>
    <dialog ref="dialog" class="modal" aria-label="Screenshot" @keydown="key" @close="at = -1">
      <div v-if="at >= 0" class="modal-box w-full max-w-[min(94vw,96rem)] p-3">
        <img :src="`/media/shot-${shots[at].id}.webp`" :alt="shots[at].alt" width="1600" height="900" class="mx-auto block max-h-[80vh] w-auto max-w-full" />
        <div class="mt-3 flex items-center gap-2">
          <p class="mr-auto font-medium">{{ shots[at].title }}</p>
          <button type="button" class="btn btn-sm" @click="step(-1)">Previous</button>
          <button type="button" class="btn btn-sm" @click="step(1)">Next</button>
          <button type="button" class="btn btn-sm btn-primary" @click="dialog.close()">Close</button>
        </div>
      </div>
      <form method="dialog" class="modal-backdrop"><button tabindex="-1">Close</button></form>
    </dialog>
  </section>
</template>
