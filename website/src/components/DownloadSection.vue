<script setup>
import { DISCORD, KOFI, LATEST, LINUX, MAC, REPO, VERSION, WEB_APP, WINDOWS, WINDOWS_ZIP } from '../data'
import CupIcon from './CupIcon.vue'
import DiscordIcon from './DiscordIcon.vue'
</script>

<template>
  <section id="download" class="wrap py-14 lg:py-20">
    <h2 class="h2">Get Mendy CAD {{ VERSION }}</h2>
    <div class="mt-8 grid gap-6 md:grid-cols-2 lg:grid-cols-3">
      <div class="flex min-w-0 flex-col rounded border border-base-300 p-6">
        <h3 class="text-2xl">Windows</h3>
        <p class="mt-2 mb-5 leading-relaxed">Run the installer. It needs no administrator. Windows may warn you about a program it does not know. To run it without installing, get the <a class="link link-secondary" :href="WINDOWS_ZIP">.zip</a>.</p>
        <a :href="WINDOWS" class="btn btn-primary mt-auto sm:self-start">Download the installer</a>
      </div>
      <div class="flex min-w-0 flex-col rounded border border-base-300 p-6">
        <h3 class="text-2xl">Linux</h3>
        <p class="mt-2 leading-relaxed">The script adds it to the applications menu. <code class="whitespace-nowrap">--remove</code> undoes that.</p>
        <pre class="my-4 overflow-x-auto rounded bg-neutral p-3 text-sm text-neutral-content"><code>tar -xzf mendy-cad-linux-x64.tar.gz
./mendy-cad/install.sh</code></pre>
        <a :href="LINUX" class="btn btn-primary mt-auto sm:self-start">Download the .tar.gz</a>
      </div>
      <div class="flex min-w-0 flex-col rounded border border-base-300 p-6 md:col-span-2 lg:col-span-1">
        <h3 class="text-2xl">macOS <span class="badge badge-outline align-middle">Experimental</span></h3>
        <p class="mt-2 mb-3 leading-relaxed">For Apple silicon and Intel, macOS 12 or later. Drag it to Applications. It is not registered with Apple, so the first start is refused:</p>
        <ol class="mb-5 list-decimal space-y-1 pl-5 leading-relaxed">
          <li>Click <b>Done</b> in the message.</li>
          <li>Open System Settings, then Privacy &amp; Security.</li>
          <li>Scroll down and click <b>Open Anyway</b>.</li>
        </ol>
        <a :href="MAC" class="btn btn-primary mt-auto sm:self-start">Download the .dmg</a>
      </div>
    </div>
    <div class="mt-6 flex min-w-0 flex-col gap-3 rounded border border-base-300 p-6 md:flex-row md:items-center">
      <div class="min-w-0">
        <h3 class="text-2xl">In the browser</h3>
        <p class="mt-2 leading-relaxed">Nothing to install: it runs on your computer, in Chrome, Edge, Firefox or Safari, and nothing is uploaded. Save keeps your parts, assemblies and drawings in the browser, and Download a Copy saves them as files. The first start loads about 14 MB. The desktop program is faster and has the AI assistant.</p>
      </div>
      <a :href="WEB_APP" target="_blank" rel="noopener" class="btn btn-outline sm:self-start md:ml-auto md:self-center">Open in the browser</a>
    </div>
    <p class="mt-5">
      Older versions are on the <a class="link link-secondary" :href="LATEST.replace('/latest', '')">releases page</a>. To build it yourself, see the <a class="link link-secondary" :href="`${REPO}#build-from-source`">README</a>.
    </p>

    <div class="sky mt-14 grid items-center gap-6 rounded border border-base-300 p-6 lg:grid-cols-[minmax(0,1fr)_auto] lg:p-10">
      <div>
        <h2 class="text-3xl">Help with the development</h2>
        <p class="mt-3 max-w-[65ch] leading-relaxed">If you like using Mendy CAD, you can help its development by donating. Donations go into new features and fixes for everyone who uses it. Bug reports are just as welcome, and so are questions and ideas on Discord.</p>
      </div>
      <div class="grid gap-3 sm:flex sm:flex-wrap">
        <a :href="KOFI" target="_blank" rel="noopener" class="btn btn-neutral"><CupIcon />Support on Ko-fi</a>
        <a :href="DISCORD" target="_blank" rel="noopener" class="btn btn-outline"><DiscordIcon />Join us on Discord</a>
        <a :href="`${REPO}/issues`" class="btn btn-outline">Report a bug</a>
      </div>
    </div>
  </section>
</template>
