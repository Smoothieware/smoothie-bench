import { describe, expect, it } from 'vitest';

import { camera_info, camera_scene } from './data/camera_contract';
import { ApiService } from '../services/ApiService';
import { CameraService } from '../services/CameraService';

describe('machine camera contract', () => {
    it('decodes the recorded calibration response through the API transport', async () => {
        const api = new ApiService({
            base_url: '/api/v1',
            fetch_impl: async input => {
                expect(input).toBe('/api/v1/machines/mill_3axis_300/cameras/overview/info');
                return Response.json(camera_info, { headers: { 'X-Bench-Api-Version': '1' } });
            },
        });
        expect(await new CameraService(api).info({
            machine_id: 'mill_3axis_300', camera_id: 'overview',
        })).toEqual({ is_ok: true, value: camera_info });
        expect(camera_info.size).toEqual([320, 240]);
        expect(camera_info.K[0][0]).toBeGreaterThan(0);
        expect(camera_info.T_world_camera[3]).toEqual([0, 0, 0, 1]);
    });

    it('types the recorded scene and its stock publication', () => {
        expect(camera_scene.nodes).toHaveLength(19);
        expect(camera_scene.nodes.some(node => node.label > 0 && node.transform.length === 12)).toBe(true);
        expect(camera_scene.part_transform.every(Number.isFinite)).toBe(true);
        expect(camera_scene.workpiece?.id).toBe('stock');
        expect(camera_scene.workpiece?.bounds_max_mm).toEqual([36, 32, 14]);
    });
});
