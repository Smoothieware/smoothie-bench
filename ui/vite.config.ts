// External
import vue from '@vitejs/plugin-vue';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

/** Bench API for `vite dev`, from `BENCH_SERVER_URL` or `BENCH_DEV_API` (for example `http://127.0.0.1:<random port>`); never a default port. */
const api: string = process.env.BENCH_SERVER_URL ?? process.env.BENCH_DEV_API ?? '';

/** Test runs set `BENCH_VITE_CACHE`: two dev servers sharing one dependency cache leave the older one serving a broken page. */
const cache_dir: string | undefined = process.env.BENCH_VITE_CACHE;

export default defineConfig({
    ...(cache_dir ? { cacheDir: cache_dir } : {}),
    plugins: [vue()],
    resolve: { alias: { '@shared-types': fileURLToPath(new URL('../shared-types', import.meta.url)) } },
    // Pages load lazily: scan every source at start, or a library first met later is re-bundled under a
    // live page, which then runs two copies of Vue and crashes.
    optimizeDeps: { entries: ['index.html', 'src/**/*.{ts,vue}', '!src/test/**'] },
    server: { proxy: api ? { '/api': { target: api, ws: true }, '/control': { target: api } } : {} },
    test: { environment: 'happy-dom', include: ['src/test/**/*.test.ts'], testTimeout: 30000 },
});
