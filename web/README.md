# BookSplice web

For the beta channel, run `npm ci` and `npm run build:beta` in this directory. Publish only `docs/beta/` to the corresponding path on the Pages branch. The root build is also used by the desktop plugin. Keep its files out of the stable deployment.

The PWA is a static client served from `docs/`. GitHub Pages publishes the repository's `docs` directory. No backend, remote fonts, analytics or CDN are required. The service worker caches only the app files. Imports and exports never enter the cache.

## Build

From the repository root, use Node.js 24 with npm, Rust stable and the WebAssembly target.

```sh
rustup target add wasm32-unknown-unknown
cd web
npm ci
npm run build
npm test
python3 -m http.server 8080 --bind 127.0.0.1 --directory ../docs
```

Open [the local app](http://127.0.0.1:8080/). A secure context is required, so use localhost or HTTPS. Reload after rebuilding. The previous app paths redirect to the site root for existing bookmarks and installed apps. Commit changes to the sources and regenerated `docs` together.

## Browser checks

Install Chrome, FFmpeg with libmp3lame and ffprobe, then run from this directory

```sh
npx playwright install webkit
node smoke.mjs
node smoke.mjs wk
```

The checks generate short audio locally, switch languages, reload offline, import two tracks, add a cover and convert. The Chrome test substitutes a browser storage handle for the native save dialog. The WebKit test saves the download and inspects it with ffprobe. Playwright WebKit is a browser engine test and does not exercise the Safari application or iOS.

## Implementation

- `credits.rs` uses the same Rust role resolver as the desktop application.
- `worker.js` probes selected files, decodes MP3 with gapless support, measures AAC encoder delay and writes the output in chunks. The worker uses WebCodecs for AAC encoding and relies on browser codec support for other formats.
- `mp4.js` handles AAC samples, MP4 edit lists, 64-bit chunk offsets, metadata and QuickTime chapter tracks. Sample tables grow with duration. The complete audio is never held in one JavaScript array.
- `text.js` holds the interface strings in both languages and fills the page while it is parsed, before the first paint.
- `app.js` handles file selection, ordering, editing, progress and cancellation. A browser without a direct save picker uses origin-private file storage. The next conversion cleans up abandoned temporary books when Web Locks is available.
- `npm run build` compiles the Rust module, bundles dependencies, copies the app and updates the cache version. The browser downloads these assets once and checks for service worker updates on subsequent online visits.
