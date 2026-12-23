// Ours
import type { DrawerPose } from './bench_cabinet';
import { SHUT_DRAWERS } from './bench_cabinet';

/** Seconds a drawer takes to slide fully out or in. */
const SLIDE_S = 0.22;

interface Slide { drawer: number; extent: number; target: 0 | 1; from: number; elapsed: number }

/** What one step of the slides changed. */
export interface SlideStep {
    /** Whether any drawer is still moving. */
    is_moving: boolean;
    /** Benches whose drawer has just arrived (fully out or fully in). */
    settled: string[];
}

/**
 * Which drawer of each bench is out, how far, and where it is going. At most one drawer per bench is out; all start shut.
 * The scene owns the clock: it calls `step` each frame and moves the drawer boxes to `pose`.
 */
export class DrawerSlides {
    private readonly slides = new Map<string, Slide>();
    private last_ms: number | null = null;

    /** The drawer wanted out on a bench, or -1 when it is shut or closing. */
    public wanted(slot_id: string): number {
        const slide = this.slides.get(slot_id);
        return slide?.target === 1 ? slide.drawer : -1;
    }

    /** Where the drawer on a bench is now, for drawing. */
    public pose(slot_id: string): DrawerPose {
        const slide = this.slides.get(slot_id);
        return slide === undefined ? SHUT_DRAWERS : { drawer: slide.drawer, extent: slide.extent };
    }

    /** Benches with a drawer out or moving. */
    public active(): [string, DrawerPose][] {
        return [...this.slides].map(([slot_id, slide]) => [slot_id, { drawer: slide.drawer, extent: slide.extent }]);
    }

    /** Whether what lies in a drawer is shown: only while the drawer is fully out and staying out. */
    public shows_items(slot_id: string, drawer: number): boolean {
        const slide = this.slides.get(slot_id);
        return slide !== undefined && slide.drawer === drawer && slide.extent === 1 && slide.target === 1;
    }

    /** Pulls a drawer out (another one on the bench shuts at once). Returns whether anything changed. */
    public open(slot_id: string, drawer: number, is_instant: boolean): boolean {
        const slide = this.slides.get(slot_id);
        if (slide?.drawer === drawer && slide.target === 1) return false;
        if (slide?.drawer === drawer) this.aim(slide, 1);
        else this.slides.set(slot_id, { drawer, extent: 0, target: 1, from: 0, elapsed: 0 });
        if (is_instant) this.slides.set(slot_id, { drawer, extent: 1, target: 1, from: 1, elapsed: 0 });
        return true;
    }

    /** Pushes the drawer of a bench in. Returns whether anything changed. */
    public close(slot_id: string, is_instant: boolean): boolean {
        const slide = this.slides.get(slot_id);
        if (slide === undefined || slide.target === 0) return false;
        if (is_instant || slide.extent === 0) this.slides.delete(slot_id); else this.aim(slide, 0);
        return true;
    }

    private aim(slide: Slide, target: 0 | 1): void {
        slide.from = slide.extent;
        slide.elapsed = 0;
        slide.target = target;
    }

    /** Moves every drawer toward where it is going; `now_ms` is a monotonic clock. */
    public step(now_ms: number, is_instant = false): SlideStep {
        const elapsed = this.last_ms === null ? 0 : Math.min(0.1, (now_ms - this.last_ms) / 1000);
        this.last_ms = now_ms;
        const settled: string[] = [];
        let is_moving = false;
        for (const [slot_id, slide] of [...this.slides]) {
            if (slide.extent === slide.target) continue;
            slide.elapsed += elapsed;
            const duration = SLIDE_S * Math.abs(slide.target - slide.from);
            const t = is_instant || duration === 0 ? 1 : Math.min(1, slide.elapsed / duration);
            slide.extent = t === 1 ? slide.target : slide.from + (slide.target - slide.from) * (t * t * (3 - 2 * t));
            if (slide.extent === slide.target) {
                settled.push(slot_id);
                if (slide.target === 0) this.slides.delete(slot_id);
            } else is_moving = true;
        }
        if (!is_moving) this.last_ms = null;
        return { is_moving, settled };
    }
}
