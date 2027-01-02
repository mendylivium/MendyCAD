<script setup>
import { PLUGINS, REPO, piping, pipingFacts, plugins } from './data'
import ClipVideo from './components/ClipVideo.vue'
import SiteFooter from './components/SiteFooter.vue'
import SiteHeader from './components/SiteHeader.vue'
</script>

<template>
  <a href="#main" class="btn btn-primary absolute left-4 top-2 z-50 -translate-y-20 focus:translate-y-0">Skip to the content</a>
  <SiteHeader :home="false" />
  <main id="main">
    <section class="sky">
      <div class="wrap grid items-center gap-8 py-10 lg:grid-cols-[minmax(0,5fr)_minmax(0,8fr)] lg:gap-12 lg:py-16">
        <div>
          <p class="font-semibold text-accent">Routing, a plugin for Mendy CAD</p>
          <h1 class="mt-2 text-[clamp(2.4rem,1.6rem+3vw,3.8rem)]">Click two ports. The pipe is there.</h1>
          <p class="mt-5 max-w-[46ch] text-lg leading-relaxed">Runs steel or glued PVC pipe between the equipment of an assembly, with elbows, flanges, bolts, valves and tees in standard sizes. When the equipment moves, the piping follows.</p>
          <div class="mt-7 flex flex-wrap gap-3">
            <a href="#install" class="btn btn-lg btn-primary">How to install it</a>
            <a href="#others" class="btn btn-lg btn-outline">Other plugins</a>
          </div>
          <p class="mt-4">Free, for Windows, Linux and macOS.</p>
        </div>
        <ClipVideo id="plugin-routing" eager :height="774" label="Mendy CAD with a pump and a tank: a port of each is clicked, the pipe with its elbows and flanges appears between them, then a valve is put on it" />
      </div>
    </section>

    <section class="wrap py-14 lg:py-20">
      <div class="grid gap-x-10 gap-y-8 sm:grid-cols-2 lg:grid-cols-3">
        <div v-for="[name, text] in piping" :key="name">
          <h2 class="text-2xl">{{ name }}</h2>
          <p class="mt-2 leading-relaxed">{{ text }}</p>
        </div>
      </div>
      <figure class="mt-12">
        <div class="frame"><img src="/media/plugin-piping.webp" alt="Two pumps and a tank joined by steel pipes with flanges, valves and elbows" loading="lazy" width="1600" height="900" class="block h-auto w-full" /></div>
        <figcaption class="mt-1.5 font-medium">Two pumps and a tank, piped with the plugin and rendered in Mendy CAD</figcaption>
      </figure>
      <dl class="mt-8 border-t border-base-300">
        <div v-for="[k, v] in pipingFacts" :key="k" class="grid gap-1 border-b border-base-300 py-3 md:grid-cols-[9rem_minmax(0,1fr)]">
          <dt class="font-semibold">{{ k }}</dt>
          <dd>{{ v }}</dd>
        </div>
      </dl>
    </section>

    <section id="others" class="border-y border-base-300 bg-base-200">
      <div class="wrap py-14 lg:py-20">
        <h2 class="h2">Other plugins</h2>
        <div class="mt-8 grid gap-8 md:grid-cols-2">
          <article v-for="p in plugins" :key="p.id">
            <div class="frame"><img :src="`/media/plugin-${p.id}.webp`" :alt="p.alt" loading="lazy" width="1200" height="750" class="block h-auto w-full" /></div>
            <h3 class="mt-4 text-2xl">{{ p.title }}</h3>
            <p class="font-semibold text-accent">{{ p.note }}</p>
            <p class="mt-2 max-w-[60ch] leading-relaxed">{{ p.text }}</p>
          </article>
        </div>
      </div>
    </section>

    <section id="install" class="wrap grid gap-12 py-14 lg:grid-cols-2 lg:gap-16 lg:py-20">
      <div>
        <h2 class="h2">Install a plugin</h2>
        <ol class="mt-6 list-decimal space-y-3 pl-6 text-lg leading-relaxed marker:font-semibold">
          <li><a class="link link-secondary" href="/#download">Get Mendy CAD</a> for your computer.</li>
          <li>Open <b>Tools</b>, <b>Options</b>, <b>Plugins</b>, then the <b>Available</b> tab.</li>
          <li>Press <b>Install</b> beside the plugin. Routing brings its own <b>Piping</b> tab, shown while an assembly is open.</li>
        </ol>
        <p class="mt-5 max-w-[60ch] leading-relaxed">When there is a newer version, the same list offers <b>Update</b>. Plugins run in the desktop program, not in the browser version.</p>
      </div>
      <div>
        <h2 class="h2">Write your own</h2>
        <p class="mt-6 max-w-[60ch] text-lg leading-relaxed">A plugin is a program that reads and writes JSON, in any language. It can add commands and features to the tree, change parts and assemblies, open its own file formats, and show panels, themes and a library of parts.</p>
        <div class="mt-6 flex flex-wrap gap-3">
          <a :href="`${REPO}/blob/master/examples/plugins/README.md`" class="btn btn-outline">Read the guide</a>
          <a :href="PLUGINS" class="btn btn-outline">Source of these plugins</a>
        </div>
      </div>
    </section>
  </main>
  <SiteFooter :home="false" />
</template>
