// Ours
import type { PlotterStroke } from '../services/plotter_guards';

/** Pixels per millimetre of the saved picture (254 dpi). */
const PX_PER_MM = 10;

/** One stroke in picture pixels, Y down. */
export interface PictureLine { color: string; width: number; points: [number, number][] }

/** The picture of a sheet: its size and lines in pixels. */
export interface Picture { width: number; height: number; lines: PictureLine[] }

/** Lays the pen strokes of a sheet out as a picture seen from above; stroke points are in the part frame, mm. */
export function lay_out_drawing(size_mm: readonly [number, number], strokes: readonly PlotterStroke[]): Picture {
    const width = Math.round(size_mm[0] * PX_PER_MM);
    const height = Math.round(size_mm[1] * PX_PER_MM);
    const lines = strokes.map(stroke => ({
        color: `rgb(${stroke.color.join(', ')})`,
        width: stroke.width_mm * PX_PER_MM,
        points: stroke.points.map(([x, y]): [number, number] => [x * PX_PER_MM, height - y * PX_PER_MM]),
    }));
    return { width, height, lines };
}

/** Paints the picture on white paper and hands it to the browser as a PNG download; false when the browser cannot. */
export async function download_drawing(file_name: string, picture: Picture): Promise<boolean> {
    const canvas = document.createElement('canvas');
    canvas.width = picture.width;
    canvas.height = picture.height;
    const paint = canvas.getContext('2d');
    if (paint === null) return false;
    paint.fillStyle = '#ffffff';
    paint.fillRect(0, 0, picture.width, picture.height);
    paint.lineCap = 'round';
    paint.lineJoin = 'round';
    for (const line of picture.lines) {
        paint.strokeStyle = line.color;
        paint.lineWidth = line.width;
        paint.beginPath();
        line.points.forEach(([x, y], index) => { if (index === 0) paint.moveTo(x, y); else paint.lineTo(x, y); });
        paint.stroke();
    }
    const blob = await new Promise<Blob | null>(resolve => canvas.toBlob(resolve, 'image/png'));
    if (blob === null) return false;
    const link = document.createElement('a');
    link.href = URL.createObjectURL(blob);
    link.download = file_name;
    link.click();
    // The picture is released a minute later, so the browser has certainly read it.
    const url = link.href;
    window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
    return true;
}
