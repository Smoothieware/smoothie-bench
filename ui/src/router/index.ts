// External
import { createRouter, createWebHistory } from 'vue-router';

/** Lazy routes keep the simulation renderer and configuration editor out of the app shell bundle. */
export const router = createRouter({
    history: createWebHistory(),
    scrollBehavior: () => ({ top: 0 }),
    routes: [
        { path: '/', name: 'home', component: () => import('../pages/HomePage.vue') },
        { path: '/workshop', name: 'workshop', component: () => import('../pages/WorkshopPage.vue') },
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
