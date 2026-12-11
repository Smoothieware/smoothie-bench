// External
import { describe, expect, it } from 'vitest';

// Ours
import type { ToolKind } from '@shared-types/generated';
import { from_hex, material_entry, new_tool, to_hex, tool_fields, tool_outline } from '../components/configuration/library/library_forms';
import { parse_tool_file } from '../stores/library_editor';

const KINDS: ToolKind[] = [
    'endmill', 'ball_endmill', 'bullnose_endmill', 'drill', 'v_bit', 'engraver', 'face_mill', 'extruder', 'laser', 'pen',
    'vacuum', 'gripper', 'probe_tip', 'camera',
];

describe('library forms', () => {
    it.each(KINDS)('describes a %s with fields the tool really has', kind => {
        const keys = tool_fields(kind).map(field => field.key);
        expect(new Set(keys).size).toBe(keys.length);
        expect(Object.keys(new_tool())).toEqual(expect.arrayContaining(keys));
    });

    it('draws a ball end mill down to a single lowest point on the axis', () => {
        const points = tool_outline({ ...new_tool(), kind: 'ball_endmill', diameter_mm: 6, length_mm: 40 })
            .split(' ').map(pair => pair.split(',').map(Number));
        const lowest = Math.max(...points.map(point => point[1]!));
        expect(lowest).toBe(40);
        expect(points.filter(point => point[1] === lowest).every(point => Math.abs(point[0]!) < 1e-9)).toBe(true);
    });

    it('draws a V-bit with the height its angle gives', () => {
        const points = tool_outline({ ...new_tool(), kind: 'v_bit', diameter_mm: 6, tip_angle_deg: 90, length_mm: 40 });
        expect(points).toContain('-3.000,37.000');
    });

    it('turns colours into text and back', () => {
        expect(from_hex(to_hex([1, 128, 255]))).toEqual([1, 128, 255]);
        expect(material_entry(null).color_srgb).toEqual([128, 128, 128]);
    });

    it('refuses a file that is not a tool library', () => {
        expect(parse_tool_file('not json')).toBeNull();
        expect(parse_tool_file('{"tool":[{"id":1}]}')).toBeNull();
        expect(parse_tool_file('null')).toBeNull();
        expect(parse_tool_file(JSON.stringify({ tool: [new_tool()] }))?.tool).toHaveLength(1);
    });
});
