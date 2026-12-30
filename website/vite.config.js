import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'

// The version shown is the one of the program.
const cargo = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8')
const version = cargo.match(/^version = "([^"]+)"/m)?.[1] ?? ''

// Pages that link here (Facebook and the like) want a full address for the
// picture. SITE_URL can name another domain; CF_PAGES_URL would be that of
// one deployment only, so it is not used.
const site = (process.env.SITE_URL ?? 'https://cad.mendyfi.site').replace(/\/$/, '')

const page = (file) => fileURLToPath(new URL(file, import.meta.url))

export default defineConfig({
  build: { rolldownOptions: { input: { main: page('index.html'), plugins: page('plugins/index.html') } } },
  plugins: [vue(), tailwindcss(), { name: 'site-url', transformIndexHtml: (html) => html.replaceAll('%SITE%', site) }],
  define: { __VERSION__: JSON.stringify(version) },
})
