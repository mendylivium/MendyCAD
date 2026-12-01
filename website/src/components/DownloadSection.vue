<script setup>
import { KOFI, LATEST, LINUX, REPO, VERSION, WINDOWS, WINDOWS_ZIP } from '../data'
import CupIcon from './CupIcon.vue'
</script>

<template>
  <section id="download" class="wrap py-14 lg:py-20">
    <h2 class="h2">Get Mendy CAD {{ VERSION }}</h2>
    <div class="mt-8 grid gap-6 md:grid-cols-2">
      <div class="flex min-w-0 flex-col rounded border border-base-300 p-6">
        <h3 class="text-2xl">Windows</h3>
        <p class="mt-2 mb-5 leading-relaxed">Run the installer. It needs no administrator. Windows may warn you about a program it does not know. To run it without installing, get the <a class="link link-secondary" :href="WINDOWS_ZIP">.zip</a>.</p>
        <a :href="WINDOWS" class="btn btn-primary mt-auto self-start">Download the installer</a>
      </div>
      <div class="flex min-w-0 flex-col rounded border border-base-300 p-6">
        <h3 class="text-2xl">Linux</h3>
        <p class="mt-2 leading-relaxed">The script adds it to the applications menu. <code class="whitespace-nowrap">--remove</code> undoes that.</p>
        <pre class="my-4 overflow-x-auto rounded bg-neutral p-3 text-sm text-neutral-content"><code>tar -xzf mendy-cad-linux-x64.tar.gz
./mendy-cad/install.sh</code></pre>
        <a :href="LINUX" class="btn btn-primary mt-auto self-start">Download the .tar.gz</a>
      </div>
    </div>
    <p class="mt-5">
      Older versions are on the <a class="link link-secondary" :href="LATEST.replace('/latest', '')">releases page</a>. To build it yourself, see the <a class="link link-secondary" :href="`${REPO}#build-from-source`">README</a>.
    </p>

    <div class="sky mt-14 grid items-center gap-6 rounded border border-base-300 p-6 lg:grid-cols-[minmax(0,1fr)_auto] lg:p-10">
      <div>
        <h2 class="text-3xl">Help with the development</h2>
        <p class="mt-3 max-w-[65ch] leading-relaxed">If you like using Mendy CAD, you can help its development by donating. Donations go into new features and fixes for everyone who uses it. Bug reports and code are just as welcome.</p>
      </div>
      <div class="flex flex-wrap gap-3">
        <a :href="KOFI" target="_blank" rel="noopener" class="btn btn-neutral"><CupIcon />Donate on Ko-fi</a>
        <a :href="`${REPO}/issues`" class="btn btn-outline">Report a bug</a>
      </div>
    </div>
  </section>
</template>
