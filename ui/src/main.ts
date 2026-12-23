// External
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import PrimeVue from 'primevue/config';
import ToastService from 'primevue/toastservice';
import Aura from '@primeuix/themes/aura';

// Ours
import App from './App.vue';
import { prefetch_workshop, router } from './router';
import { create_services, services_key, ws_url_for } from './services';
import type { WorkerLike } from './services/heightfield_protocol';
import { DiagnosticsService, diagnostics_key, install_global_error_handlers } from './services/diagnostics_service';
import { start_early_reads } from './workshop/early_reads';

/** Base path of the API (the UI is served on the same origin, or through the dev proxy). */
const API_BASE = '/api/v1';

/** Starts the heightfield decoding worker; null when module workers are unavailable (decoding then runs inline). */
function make_heightfield_worker(): WorkerLike | null {
    if (typeof Worker === 'undefined') {
        return null;
    }
    return new Worker(new URL('./services/heightfield.worker.ts', import.meta.url), { type: 'module' });
}

/** Creates and mounts the application. */
function bootstrap(): void {
    const app = createApp(App);
    app.use(createPinia());
    app.use(router);
    // The application is dark: PrimeVue applies its dark tokens under this class.
    document.documentElement.classList.add('app-dark');
    app.use(PrimeVue, { theme: { preset: Aura, options: { darkModeSelector: '.app-dark' } } });
    app.use(ToastService);
    const diagnostics = new DiagnosticsService();
    app.provide(diagnostics_key, diagnostics);
    app.onUnmount(install_global_error_handlers(app, diagnostics, window));
    const services = create_services({
        base_url: API_BASE,
        ws_url: ws_url_for(window.location, API_BASE),
        fetch_impl: window.fetch.bind(window),
        socket_factory: url => new WebSocket(url),
        worker_factory: make_heightfield_worker,
        diagnostics,
    });
    app.provide(services_key, services);
    // Opened on the workshop: its room data and stored machines are read while the page's code downloads.
    start_early_reads(services, window.location.pathname);
    app.mount('#app');
    void router.isReady().then(prefetch_workshop);
}

bootstrap();
