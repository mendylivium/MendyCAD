<script setup>
import { keys } from '../data'
</script>

<template>
  <section id="controls" class="border-y border-base-300 bg-base-200">
    <div class="wrap grid gap-8 py-14 lg:grid-cols-[minmax(0,2fr)_minmax(0,3fr)] lg:py-20">
      <div>
        <h2 class="h2">Your hands already know it</h2>
        <p class="mt-4 max-w-[45ch] text-lg leading-relaxed">If you come from SolidWorks, the feature tree, the PropertyManager, smart dimensions and the mouse will feel familiar.</p>
      </div>
      <table class="table">
        <thead class="sr-only">
          <tr><th scope="col">Input</th><th scope="col">Action</th></tr>
        </thead>
        <tbody>
          <tr v-for="[k, what] in keys" :key="k">
            <th scope="row" class="w-1/2 font-normal"><kbd class="kbd h-auto py-0.5 text-left">{{ k }}</kbd></th>
            <td class="text-base">{{ what }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
