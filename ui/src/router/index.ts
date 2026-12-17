// External
import { createRouter, createWebHistory } from 'vue-router';

/** The workshop page, the heaviest route (Three.js and the whole room). */
const load_workshop = (): Promise<unknown> => import('../pages/WorkshopPage.vue');

/**
 * Route prefetching: once the first page is shown and the browser is idle, the workshop's code is fetched and parsed in
 * the background, so going to the workshop from any other page starts building the room at once.
 */
export function prefetch_workshop(): void {
    const idle = (globalThis as { requestIdleCallback?: (callback: () => void, options: { timeout: number }) => number }).requestIdleCallback;
    const start = (): void => { void load_workshop().catch(() => undefined); }; // A failed prefetch is retried by the real navigation.
    if (idle) idle(start, { timeout: 5000 }); else setTimeout(start, 2000);
}

/** Lazy routes keep the simulation renderer and configuration editor out of the app shell bundle. */
export const router = createRouter({
    history: createWebHistory(),
    scrollBehavior: () => ({ top: 0 }),
    routes: [
        { path: '/', name: 'home', component: () => import('../pages/HomePage.vue') },
        { path: '/workshop', name: 'workshop', component: load_workshop },
        { path: '/welcome', name: 'welcome', component: () => import('../pages/FirstRunPage.vue') },
        { path: '/dev/fields', name: 'dev_fields', component: () => import('../pages/FieldsPlaygroundPage.vue') },
        { path: '/boards/:board_id', name: 'board_detail', component: () => import('../pages/BoardDetailPage.vue') },
        { path: '/boards', name: 'boards', component: () => import('../pages/BoardsPage.vue') },
        { path: '/configuration/wizard/:definition_id/:step_id', name: 'wizard', component: () => import('../pages/WizardPage.vue') },
        { path: '/configuration/:section?', name: 'configuration', component: () => import('../pages/ConfigurationPage.vue') },
        { path: '/recordings', name: 'recordings', component: () => import('../pages/RecordingsPage.vue') },
        { path: '/settings', name: 'settings', component: () => import('../pages/SettingsPage.vue') },
        { path: '/simulation/:session_id?', name: 'simulation', component: () => import('../pages/SimulationPage.vue') },
        { path: '/:pathMatch(.*)*', name: 'not_found', component: () => import('../pages/NotFoundPage.vue') },
    ],
});
