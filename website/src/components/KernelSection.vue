<script setup>
import { KERNEL, kernel } from '../data'
</script>

<template>
  <section id="kernel" class="bg-neutral text-neutral-content">
    <div class="wrap grid items-start gap-8 py-14 lg:grid-cols-[minmax(0,5fr)_minmax(0,7fr)] lg:gap-12 lg:py-20">
      <div>
        <h2 class="h2">Our own kernel, in the making</h2>
        <p class="mt-4 max-w-[52ch] text-lg leading-relaxed">
          Behind every CAD program is a kernel: the part that works out the exact faces and edges of a solid. Mendy CAD uses OpenCASCADE, which has proved itself for decades. Beside it, we are writing our own: mendy-brep, from the ground up in Rust.
        </p>
        <p class="mt-4 max-w-[52ch] leading-relaxed">
          It is not in the program you download yet: first it has to build every shape right. It is open source, so you can follow the work, or use it in a program of yours.
        </p>
        <a :href="KERNEL" class="btn btn-primary mt-6">mendy-brep on GitHub</a>
      </div>
      <dl class="border-t border-neutral-content/30">
        <div v-for="[k, v] in kernel" :key="k" class="grid gap-1 border-b border-neutral-content/30 py-3 md:grid-cols-[8rem_minmax(0,1fr)]">
          <dt class="font-display text-lg font-semibold">{{ k }}</dt>
          <dd class="leading-relaxed">{{ v }}</dd>
        </div>
      </dl>
    </div>
  </section>
</template>
