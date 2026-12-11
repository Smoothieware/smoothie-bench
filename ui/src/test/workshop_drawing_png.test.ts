import { describe, expect, it } from 'vitest';
import { lay_out_drawing } from '../workshop/drawing_png';

describe('saved drawing', () => {
    it('scales the sheet and puts the machine Y axis up the picture', () => {
        const picture = lay_out_drawing([100, 50], [{ pen_id: 1, color: [10, 20, 30], width_mm: 0.5, points: [[0, 0, 0], [100, 50, 0]] }]);
        expect([picture.width, picture.height]).toEqual([1000, 500]);
        expect(picture.lines[0]).toEqual({ color: 'rgb(10, 20, 30)', width: 5, points: [[0, 500], [1000, 0]] });
    });
});
