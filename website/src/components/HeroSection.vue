<script setup>
import { LINUX, VERSION, WEB_APP, WINDOWS } from '../data'
import ClipVideo from './ClipVideo.vue'

const linux = /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent)
</script>

<template>
  <section class="sky">
    <div class="wrap grid items-center gap-8 py-10 lg:grid-cols-[minmax(0,5fr)_minmax(0,8fr)] lg:gap-12 lg:py-16">
      <div>
        <h1 class="text-[clamp(2.6rem,1.6rem+4vw,4.4rem)]"><span class="block">Design freely.</span> <span class="block">Build precisely.</span></h1>
        <p class="mt-5 max-w-[46ch] text-lg leading-relaxed">
          Mendy CAD is a parametric 3D CAD program for Windows, Linux and the browser. Parts, assemblies, drawings, motion studies and renders stay tied to their dimensions, so any of them can change later.
        </p>
        <div class="mt-7 flex flex-wrap gap-3">
          <a :href="WINDOWS" class="btn btn-lg" :class="linux ? 'btn-outline' : 'btn-primary order-first'">Download for Windows</a>
          <a :href="LINUX" class="btn btn-lg" :class="linux ? 'btn-primary order-first' : 'btn-outline'">Download for Linux</a>
        </div>
        <p class="mt-4">Version {{ VERSION }}. Free and open source, with no account and no subscription.</p>
        <p class="mt-2">Or <a class="link link-secondary" :href="WEB_APP" target="_blank" rel="noopener">try it in your browser</a> <span class="badge badge-sm badge-warning align-middle">Beta</span></p>
      </div>
      <ClipVideo id="hero-esp8266" eager :width="1280" :height="774" label="Mendy CAD modelling an ESP8266 case: a dimensioned sketch with rounded corners is extruded and shelled, then given mounting standoffs, side vents and a USB port" />
    </div>
  </section>
</template>
