import { describe, expect, it } from 'vitest';

import { DEVICE_FIELDS } from '../components/configuration/devices/device_fields';

describe('camera image size fields', () => {
    it('state the accepted range', () => {
        const units = DEVICE_FIELDS.camera.filter(field => field.path === 'image/width' || field.path === 'image/height').map(field => field.unit);
        expect(units).toEqual(['pixels, 16 to 4096', 'pixels, 16 to 4096']);
    });
});
