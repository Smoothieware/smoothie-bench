// External
import { mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ref } from 'vue';

// Ours
import PanelScreenRunners from '../components/workshop/PanelScreenRunners.vue';
import { InspectionHands } from '../three/workshop/inspection_hands';

vi.mock('../workshop/use_panel_runners', () => ({
    use_panel_runners: () => ({ runners: ref([{ item_id: 'mill', url: '', width: 10, height: 10 }]), on_message: () => undefined, forget: () => undefined }),
}));

const turn = (): Promise<void> => new Promise(resolve => { setTimeout(resolve, 5); });

/** Hands over a SYNTHETIC live stock, with B already pressed. */
function holding_b() {
    const compare = vi.fn();
    const control = { state: { section: null }, compare };
    const host = { parts: { live_tiles: { inspection: control, piece: null } }, wake: () => undefined };
    const hands = new InspectionHands(host as unknown as ConstructorParameters<typeof InspectionHands>[0]);
    hands['begin_key_compare']();
    return { compare, release: () => window.dispatchEvent(new KeyboardEvent('keyup', { key: 'b' })) };
}

afterEach(() => { vi.restoreAllMocks(); document.body.innerHTML = ''; });

describe('keyboard focus and the panel pages', () => {
    it('hands focus back when a panel page takes it, and leaves other controls alone', async () => {
        const view = mount(PanelScreenRunners, { attachTo: document.body });
        const frame = view.find('iframe').element as HTMLIFrameElement;
        const active = vi.spyOn(document, 'activeElement', 'get').mockReturnValue(frame);
        const blur = vi.spyOn(frame, 'blur');
        window.dispatchEvent(new Event('blur'));
        await turn();
        expect(blur).toHaveBeenCalledTimes(1);
        active.mockReturnValue(document.createElement('iframe'));
        window.dispatchEvent(new Event('blur'));
        await turn();
        expect(blur).toHaveBeenCalledTimes(1);
        view.unmount();
    });

    it('keeps a held B through a blur that gives focus back, and ends it on release', async () => {
        vi.spyOn(document, 'hasFocus').mockReturnValue(true);
        const { compare, release } = holding_b();
        window.dispatchEvent(new Event('blur'));
        await turn();
        expect(compare.mock.calls).toEqual([[true]]);
        release();
        expect(compare.mock.calls).toEqual([[true], [false]]);
    });

    it.each([['the page loses focus', false, false], ['another frame keeps focus', true, true]])('ends a held B when %s', async (_name, has_focus, in_frame) => {
        vi.spyOn(document, 'hasFocus').mockReturnValue(has_focus);
        if (in_frame) vi.spyOn(document, 'activeElement', 'get').mockReturnValue(document.createElement('iframe'));
        const { compare } = holding_b();
        window.dispatchEvent(new Event('blur'));
        await turn();
        expect(compare.mock.calls).toEqual([[true], [false]]);
    });
});
