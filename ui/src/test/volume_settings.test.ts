import { mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import VolumeSettings from '../components/workshop/VolumeSettings.vue';
import { bench_sound, set_muted } from '../sound';
import { LOOP_SAMPLES } from '../sound/machine_sounds';
import { load_volumes } from '../sound/preferences';

describe('volume settings', () => {
    afterEach(() => { vi.restoreAllMocks(); set_muted(false); localStorage.clear(); });

    it('saves the motor volume alone and plays a motor at it', async () => {
        const sample = vi.spyOn(bench_sound, 'sample').mockImplementation(() => undefined);
        const wrapper = mount(VolumeSettings);
        await wrapper.get('[data-testid="volume-motors"]').setValue('0.3');
        expect(load_volumes()).toMatchObject({ motors: 0.3, tools: 1, master: 1 });
        expect(sample).toHaveBeenCalledWith(LOOP_SAMPLES.motors);
        await wrapper.get('[data-testid="volumes-reset"]').trigger('click');
        expect(load_volumes().motors).toBe(1);
    });
    it('says when everything is muted and offers to unmute', async () => {
        set_muted(true);
        const wrapper = mount(VolumeSettings);
        await wrapper.get('[data-testid="volumes-muted"] button').trigger('click');
        expect(wrapper.find('[data-testid="volumes-muted"]').exists()).toBe(false);
        expect(bench_sound.enabled).toBe(true);
    });
});
