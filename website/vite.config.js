import { readFileSync } from 'node:fs'
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'

// The version shown is the one of the program.
const cargo = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8')
const version = cargo.match(/^version = "([^"]+)"/m)?.[1] ?? ''

// Pages that link here want a full address for the picture. Set SITE_URL to
// your own domain; Cloudflare Pages fills in CF_PAGES_URL by itself.
const site = (process.env.SITE_URL ?? process.env.CF_PAGES_URL ?? '').replace(/\/$/, '')

export default defineConfig({
  plugins: [vue(), tailwindcss(), { name: 'site-url', transformIndexHtml: (html) => html.replaceAll('%SITE%', site) }],
  define: { __VERSION__: JSON.stringify(version) },
})
