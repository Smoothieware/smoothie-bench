// External
import vue from '@vitejs/plugin-vue';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

/** Bench API for `vite dev`, from `BENCH_SERVER_URL` or `BENCH_DEV_API` (for example `http://127.0.0.1:<random port>`); never a default port. */
const api: string = process.env.BENCH_SERVER_URL ?? process.env.BENCH_DEV_API ?? '';

export default defineConfig({
    plugins: [vue()],
    resolve: { alias: { '@shared-types': fileURLToPath(new URL('../shared-types', import.meta.url)) } },
    server: { proxy: api ? { '/api': { target: api, ws: true } } : {} },
    test: { environment: 'happy-dom', include: ['src/test/**/*.test.ts'], testTimeout: 30000 },
});
