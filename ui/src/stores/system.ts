// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { HealthResponse, VersionInfo } from '@shared-types/generated';
import { use_services } from '../services';
import { API_VERSION } from '../services/ApiService';
import type { ConnectionState } from '../services/WebSocketService';

/** App-wide connection, discovery and health, independent of the current route. */
export const use_system_store = defineStore('system', () => {
    const services = use_services();
    const connection_state = ref<ConnectionState>(services.ws.connection_state);
    const version = shallowRef<VersionInfo | null>(null);
    const health = shallowRef<HealthResponse | null>(null);
    const is_version_mismatch = computed(() => version.value !== null && version.value.api_version !== API_VERSION);
    let active_request: AbortController | null = null;

    /** Reload facts after the socket reconnects or the reader requests a retry. */
    async function refresh(): Promise<void> {
        active_request?.abort();
        const request = new AbortController();
        active_request = request;
        const [discovery, status] = await Promise.all([
            services.system.version(request.signal),
            services.api.get_health(request.signal),
        ]);
        if (request.signal.aborted) return;
        if (discovery.is_ok) version.value = discovery.value;
        if (status.is_ok) health.value = status.value;
    }

    /** Owns one socket for the mounted application. */
    function start(on_connected: () => void): () => void {
        const cleanup = services.ws.on_state(state => {
            connection_state.value = state;
            if (state === 'open') {
                void refresh();
                on_connected();
            }
        });
        services.ws.connect();
        connection_state.value = services.ws.connection_state;
        void refresh();
        return () => {
            cleanup();
            active_request?.abort();
            services.ws.disconnect();
        };
    }

    /** Reconnect now, including after a server upgrade rejected an earlier handshake. */
    function retry(): void {
        services.ws.disconnect();
        services.ws.connect();
        void refresh();
    }

    return { connection_state, version, health, is_version_mismatch, start, retry };
});
