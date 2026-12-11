import { flushPromises, mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { afterEach, describe, expect, it, vi } from 'vitest';

import PortRedirectExplainer from '../components/boards/PortRedirectExplainer.vue';
import CopyableUrl from '../components/common/CopyableUrl.vue';

const render = (url: string) => mount(CopyableUrl, { props: { url }, global: { plugins: [PrimeVue] } });

describe('copyable address', () => {
    afterEach(() => vi.unstubAllGlobals());

    it('copies the address and offers to open web addresses only', async () => {
        const writeText = vi.fn(async () => undefined);
        vi.stubGlobal('navigator', { clipboard: { writeText } });
        const web = render('http://127.0.0.1:9014/');
        await web.find('button').trigger('click');
        await flushPromises();
        expect(writeText).toHaveBeenCalledWith('http://127.0.0.1:9014/');
        expect(web.find('[role="status"]').text()).toBe('Copied');
        expect(web.find('a').attributes('rel')).toBe('noopener');
        expect(render('ws://127.0.0.1:9015/').find('a').exists()).toBe(false);
    });

    it('asks for a manual copy without clipboard access', async () => {
        vi.stubGlobal('navigator', {});
        const web = render('ws://127.0.0.1:9015/');
        await web.find('button').trigger('click');
        await flushPromises();
        expect(web.find('[role="status"]').text()).toBe('Press Ctrl+C');
    });

    it('explains the redirects', () => {
        expect(mount(PortRedirectExplainer).text()).toContain('private network inside smoothie-bench');
    });
});
