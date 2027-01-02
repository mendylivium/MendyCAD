<script setup>
import { DISCORD, EMAIL, KOFI, LATEST, LINUX, MAC, PLUGINS, REPO, VERSION, WEB_APP, WINDOWS } from '../data'

// Off the first page, its sections are a page away.
const { home = true } = defineProps({ home: { type: Boolean, default: true } })
const to = (h) => (home || !h.startsWith('#') ? h : `/${h}`)
const out = (h) => h.startsWith('http') || h === WEB_APP
const groups = [
  ['Mendy CAD', [['Showcase', '#showcase'], ['Projects', '#projects'], ['Gallery', '#gallery'], ['Features', '#features'], ['Plugins', '/plugins/']]],
  ['Download', [['Windows', WINDOWS], ['Linux', LINUX], ['macOS', MAC], ['In the browser', WEB_APP], ['All versions', LATEST.replace('/latest', '')]]],
  ['Help', [['How to install', `${REPO}#install`], ['Controls', '#controls'], ['Report a bug', `${REPO}/issues`], ['Ask on Discord', DISCORD]]],
  ['Project', [['Source code', REPO], ['Plugin catalog', PLUGINS], ['License', `${REPO}/blob/master/LICENSE.txt`], ['Support on Ko-fi', KOFI]]],
]
// A file to download stays in this tab; a page opens beside it.
const file = (h) => h.includes('/latest/download/')
</script>

<template>
  <footer class="border-t border-base-300 bg-base-200">
    <div class="wrap pt-12 pb-10">
      <div class="grid gap-10 lg:grid-cols-[minmax(0,1fr)_minmax(0,2.2fr)] lg:gap-16">
        <div>
          <h2 class="text-2xl">Contact</h2>
          <p class="mt-3 max-w-[40ch] leading-relaxed">Questions about Mendy CAD, or something you would rather not post in public? Write to us.</p>
          <a :href="`mailto:${EMAIL}`" class="link link-secondary mt-3 inline-block py-1 text-lg font-semibold">{{ EMAIL }}</a>
        </div>
        <nav class="grid grid-cols-2 gap-x-6 gap-y-8 sm:grid-cols-4" aria-label="Footer">
          <div v-for="[title, links] in groups" :key="title">
            <h3 class="text-lg">{{ title }}</h3>
            <ul class="mt-2">
              <li v-for="[t, h] in links" :key="t">
                <a :href="to(h)" :target="out(h) && !file(h) ? '_blank' : null" :rel="out(h) && !file(h) ? 'noopener' : null" class="link link-hover inline-block py-1.5">{{ t }}</a>
              </li>
            </ul>
          </div>
        </nav>
      </div>
      <!-- A title block, as on a drawing. -->
      <div class="mt-10 grid border border-base-content/60 text-sm md:grid-cols-[minmax(0,3fr)_minmax(0,1fr)_minmax(0,1fr)]">
        <p class="border-b border-base-content/60 p-4 leading-relaxed md:row-span-2 md:border-r md:border-b-0">
          Mendy CAD is independent. It is not affiliated with, endorsed by or sponsored by Dassault Systèmes. SOLIDWORKS is a registered trademark of Dassault Systèmes SolidWorks Corporation, named here only to describe a familiar way of working. No SolidWorks code or artwork is used.
        </p>
        <p class="border-b border-base-content/60 p-4 md:border-r"><span class="block">Title</span><strong class="font-display text-lg">Mendy CAD</strong></p>
        <p class="border-b border-base-content/60 p-4"><span class="block">Revision</span><strong class="font-display text-lg">{{ VERSION }}</strong></p>
        <p class="border-b border-base-content/60 p-4 md:border-r md:border-b-0"><span class="block">License</span><a class="link font-display text-lg font-semibold" :href="`${REPO}/blob/master/LICENSE.txt`">GPL-3.0</a></p>
        <p class="p-4"><span class="block">Source</span><a class="link font-display text-lg font-semibold" :href="REPO">GitHub</a></p>
      </div>
    </div>
  </footer>
</template>
