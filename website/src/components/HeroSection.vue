<script setup>
import { LINUX, MAC, VERSION, WEB_APP, WINDOWS } from '../data'
import ClipVideo from './ClipVideo.vue'

const linux = /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent)
// (An iPad says it is a Mac too, but one that is touched.)
const mac = /Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints < 2
</script>

<template>
  <section class="sky">
    <div class="wrap grid items-center gap-8 py-10 lg:grid-cols-[minmax(0,5fr)_minmax(0,8fr)] lg:gap-12 lg:py-16">
      <div>
        <h1 class="text-[clamp(2.6rem,1.6rem+4vw,4.4rem)]"><span class="block">Design freely.</span> <span class="block">Build precisely.</span></h1>
        <p class="mt-5 max-w-[46ch] text-lg leading-relaxed">
          Mendy CAD is a parametric 3D CAD program for Windows, Linux, macOS and the browser. Parts, assemblies, drawings, motion studies and renders stay tied to their dimensions, so any of them can change later.
        </p>
        <div class="mt-7 grid gap-3 sm:max-w-[30rem] sm:grid-cols-2 lg:max-w-[22rem] lg:grid-cols-1 xl:max-w-[30rem] xl:grid-cols-2">
          <a :href="WINDOWS" class="btn btn-lg" :class="linux || mac ? 'btn-outline' : 'btn-primary order-first'">Download for Windows</a>
          <a :href="LINUX" class="btn btn-lg" :class="linux ? 'btn-primary order-first' : 'btn-outline'">Download for Linux</a>
          <a :href="MAC" class="btn btn-lg" :class="mac ? 'btn-primary order-first' : 'btn-outline'">Download for macOS</a>
          <a :href="WEB_APP" target="_blank" rel="noopener" class="btn btn-lg btn-outline">Open the Web Version</a>
        </div>
        <p class="mt-4">Version {{ VERSION }}. Free and open source, with no account and no subscription.</p>
      </div>
      <ClipVideo id="hero-helmet-hook" eager :width="1280" :height="774" label="Mendy CAD modelling a helmet wall hook: a dimensioned plate is extruded, a hook profile with sketch fillets is extruded from its middle, the plate's face is filleted and two screw holes are cut through" />
    </div>
  </section>
</template>
