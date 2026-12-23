// External
import type * as THREE from 'three';

// Ours
import type { Hand } from './hand';
import type { RoomPick } from './room_pick';
import type { WorkshopSceneEvents } from './scene_events';
import type { WorkshopScene } from './WorkshopScene';
import { wheel_intent } from './wheel_intent';
import { DIAL_FEED } from './panel_dial';
import { WHEEL_POINTS } from '../../workshop/override_dial';

interface Navigation {
    scene: WorkshopScene;
    hand: Hand;
    events: WorkshopSceneEvents;
    picking: RoomPick;
    aim: (event: MouseEvent) => THREE.Raycaster;
}

/** Camera and context gestures stay separate from the hand's press, carry and release. */
export function room_navigation({ scene, hand, events, picking, aim }: Navigation) {
    const { canvas, eye } = scene;

    /** A wheel rotates the carried object. Otherwise it approaches the pointed-at detail. */
    function wheel(event: WheelEvent): void {
        const delta = event.deltaY || event.deltaX;
        if (!delta) return;
        scene.inspection.clear();
        if (hand.wheel(event)) { event.preventDefault(); return; }
        if (event.target !== canvas) return;
        event.preventDefault();
        // A wheel over a feed dial turns the dial, not the camera.
        const over = aim(event) && picking.hit();
        const points = event.shiftKey ? 1 : WHEEL_POINTS;
        if (over?.mesh === DIAL_FEED && scene.dials.step(over.id, delta < 0 ? points : -points)) return;
        if (scene.view?.kind === 'machine' && scene.rail.wheel(event)) return;
        if (scene.navigation.active) {
            const rect = canvas.getBoundingClientRect();
            if (event.clientX < rect.left || event.clientX >= rect.right - eye.covered_px || event.clientY < rect.top || event.clientY >= rect.bottom) return;
            scene.navigation.wheel(delta, event.deltaMode, aim(event).ray, picking.hit()?.point);
            return;
        }
        const { level, bench_index } = scene.focus;
        const intent = wheel_intent(delta, level, scene.view !== null, eye.zoom());
        if (intent.kind === 'level') events.on_focus_request(bench_index, intent.level);
        if (intent.kind !== 'zoom') return;
        aim(event);
        eye.zoom_step(delta, intent.min, intent.max, delta < 0 ? picking.hit()?.point : undefined);
        scene.wake();
    }

    /** A double click on the stage or bare floor restores framing. Panel controls keep their own clicks. */
    function double(event: MouseEvent): void {
        aim(event);
        const hit = picking.hit();
        if (hit?.mesh === DIAL_FEED) { scene.dials.reset(hit.id); return; }
        if (hit && picking.is_control(hit)) return;
        if (scene.view) {
            if (scene.view.kind === 'machine' && !scene.rail.held) scene.inspection.double(hit, event, () => scene.reset_view());
            return;
        }
        if (hit) events.on_item_double?.(hit.id);
        else scene.reset_view();
    }

    /** Only an item in the ordinary room can open the item menu. */
    function context(event: MouseEvent): void {
        event.preventDefault();
        scene.inspection.clear();
        if (scene.view || hand.is_carrying) return;
        aim(event);
        const hit = picking.hit();
        if (hit) events.on_item_context?.(hit.id, event.clientX, event.clientY);
    }

    return { wheel, double, context };
}
