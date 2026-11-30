<script setup>
import { areas, REPO } from '../data'
</script>

<template>
  <section id="features" class="wrap py-14 lg:py-20">
    <h2 class="h2">What you can do with it</h2>
    <dl class="mt-8 border-t border-base-300">
      <div v-for="[name, text] in areas" :key="name" class="grid gap-1 border-b border-base-300 py-4 md:grid-cols-[13rem_minmax(0,1fr)]">
        <dt class="font-display text-xl font-semibold">{{ name }}</dt>
        <dd class="max-w-[80ch] leading-relaxed">{{ text }}</dd>
      </div>
    </dl>
    <div class="mt-8 max-w-[75ch] border-l-4 border-primary pl-4 leading-relaxed">
      <h3 class="text-xl">Before you rely on it</h3>
      <p class="mt-2">
        This is early software. Save often, and keep a STEP export of anything important. Sheet metal is not there yet, Wrap works on cylinders only, and closed formats such as SLDPRT or IPT have to be saved as STEP first. The
        <a class="link link-secondary" :href="`${REPO}#not-available-yet`">README</a> lists the rest.
      </p>
    </div>
  </section>
</template>
