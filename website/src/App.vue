<script setup>
import SiteHeader from './components/SiteHeader.vue'
import HeroSection from './components/HeroSection.vue'
import ShowcaseTree from './components/ShowcaseTree.vue'
import ProjectsSection from './components/ProjectsSection.vue'
import PluginsSection from './components/PluginsSection.vue'
import GallerySection from './components/GallerySection.vue'
import CapabilityTable from './components/CapabilityTable.vue'
import ControlsSection from './components/ControlsSection.vue'
import DownloadSection from './components/DownloadSection.vue'
import SiteFooter from './components/SiteFooter.vue'
</script>

<template>
  <a href="#main" class="btn btn-primary absolute left-4 top-2 z-50 -translate-y-20 focus:translate-y-0">Skip to the content</a>
  <SiteHeader />
  <main id="main">
    <HeroSection />
    <ShowcaseTree />
    <ProjectsSection />
    <PluginsSection />
    <GallerySection />
    <CapabilityTable />
    <ControlsSection />
    <DownloadSection />
  </main>
  <SiteFooter />
</template>
