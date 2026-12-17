// External
import * as THREE from 'three';
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js';

/** How the room is lit: follow the clock, or stay at day or night. */
export type DaylightMode = 'clock' | 'day' | 'night';

/** Light levels of one moment. */
export interface DaylightLook { sky: number; hemisphere: number; lamp: number; lamp_color: number }

const DAY: DaylightLook = { sky: 0x1b1d22, hemisphere: 1.1, lamp: 1.4, lamp_color: 0xffffff };
const NIGHT: DaylightLook = { sky: 0x0b0c10, hemisphere: 0.55, lamp: 0.7, lamp_color: 0xffd9a0 };

function mix_color(a: number, b: number, t: number): number {
    return new THREE.Color(a).lerp(new THREE.Color(b), t).getHex();
}

/** The look at a local hour (0 to 24): full day from 8 to 17, full night from 21 to 5, a smooth change between. */
export function daylight_at(hour: number): DaylightLook {
    const h = ((hour % 24) + 24) % 24;
    const night = h >= 21 || h < 5 ? 1 : h >= 17 ? (h - 17) / 4 : h >= 5 && h < 8 ? 1 - (h - 5) / 3 : 0;
    return {
        sky: mix_color(DAY.sky, NIGHT.sky, night),
        hemisphere: DAY.hemisphere + (NIGHT.hemisphere - DAY.hemisphere) * night,
        lamp: DAY.lamp + (NIGHT.lamp - DAY.lamp) * night,
        lamp_color: mix_color(DAY.lamp_color, NIGHT.lamp_color, night),
    };
}

/** The look for a mode at a given local hour. */
export function look_for(mode: DaylightMode, hour: number): DaylightLook {
    return mode === 'day' ? DAY : mode === 'night' ? NIGHT : daylight_at(hour);
}

/** The scene's lights, which a mode can re-tint. */
export function install_lights(scene: THREE.Scene): (mode: DaylightMode) => void {
    const hemisphere = new THREE.HemisphereLight(0xdfe6f0, 0x2a2a30, DAY.hemisphere);
    const lamp = new THREE.DirectionalLight(0xffffff, DAY.lamp);
    lamp.position.set(1.5, 3, 3);
    scene.add(hemisphere, lamp);
    scene.environmentIntensity = DAY.hemisphere * 0.35;
    scene.background = new THREE.Color(DAY.sky);
    return mode => {
        const now = new Date();
        const look = look_for(mode, now.getHours() + now.getMinutes() / 60);
        scene.background = new THREE.Color(look.sky);
        scene.environmentIntensity = look.hemisphere * 0.35;
        hemisphere.intensity = look.hemisphere;
        lamp.intensity = look.lamp;
        lamp.color.setHex(look.lamp_color);
    };
}

/** Give polished tools broad reflections between lamp highlights, baked once per room. */
export function install_reflections(scene: THREE.Scene, renderer: THREE.WebGLRenderer): () => void {
    const studio = new RoomEnvironment();
    const generator = new THREE.PMREMGenerator(renderer);
    try {
        const target = generator.fromScene(studio, 0.04);
        scene.environment = target.texture;
        return () => {
            if (scene.environment === target.texture) scene.environment = null;
            target.dispose();
        };
    } finally {
        studio.dispose();
        generator.dispose();
    }
}
