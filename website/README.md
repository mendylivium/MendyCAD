# Mendy CAD website

Vue, Vite, Tailwind CSS and daisyUI. A static page, without trackers.

```bash
npm ci
npm run dev      # http://localhost:5173
npm run build    # into dist/
```

## Cloudflare Pages

Create a project from this repository, with these settings:

| Setting | Value |
|---|---|
| Framework preset | None |
| Root directory | `website` |
| Build command | `npm run build` |
| Build output directory | `dist` |
| Environment variable (optional) | `SITE_URL` = the domain, if not `https://cad.mendyfi.site` |

The version on the page comes from `Cargo.toml` at the top of the repository.

## Pages

`index.html` is the first page, `plugins/index.html` the one of the plugins (`/plugins/`).
The texts of both are in `src/data.js`.

## Pictures and videos

They are in `public/media`, recorded in the program itself. The texts beside
them are in `src/data.js`.
