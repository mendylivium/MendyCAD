<script setup>
import { REPO, VERSION } from '../data'
</script>

<template>
  <footer class="wrap pb-12">
    <!-- A title block, as on a drawing. -->
    <div class="grid border border-base-content/60 text-sm md:grid-cols-[minmax(0,3fr)_minmax(0,1fr)_minmax(0,1fr)]">
      <p class="border-b border-base-content/60 p-4 leading-relaxed md:row-span-2 md:border-r md:border-b-0">
        Mendy CAD is independent. It is not affiliated with, endorsed by or sponsored by Dassault Systèmes. SOLIDWORKS is a registered trademark of Dassault Systèmes SolidWorks Corporation, named here only to describe a familiar way of working. No SolidWorks code or artwork is used.
      </p>
      <p class="border-b border-base-content/60 p-4 md:border-r"><span class="block">Title</span><strong class="font-display text-lg">Mendy CAD</strong></p>
      <p class="border-b border-base-content/60 p-4"><span class="block">Revision</span><strong class="font-display text-lg">{{ VERSION }}</strong></p>
      <p class="border-b border-base-content/60 p-4 md:border-r md:border-b-0"><span class="block">License</span><a class="link font-display text-lg font-semibold" :href="`${REPO}/blob/master/LICENSE.txt`">GPL-3.0</a></p>
      <p class="p-4"><span class="block">Source</span><a class="link font-display text-lg font-semibold" :href="REPO">GitHub</a></p>
    </div>
  </footer>
</template>
