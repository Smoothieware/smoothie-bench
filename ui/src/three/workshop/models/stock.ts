// External
import * as THREE from 'three';

// Ours
import { legend } from './legend';
import { Builder, box, cyl, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);

interface Material { colour: string; rough: number; metal: number; kind: 'metal' | 'wood' | 'plastic' | 'foam' | 'paper' | 'soft' | 'glass'; grain?: string }

const MATERIALS: Array<[RegExp, Material]> = [
    [/aluminium_composite|composite_panel/, { colour: '#cfd2d6', rough: 0.4, metal: 0.7, kind: 'metal' }],
    [/anodised/, { colour: '#2a6ac8', rough: 0.35, metal: 0.8, kind: 'metal' }],
    [/7075/, { colour: '#b4b8bc', rough: 0.4, metal: 0.9, kind: 'metal' }],
    [/aluminum|aluminium/, { colour: '#c4c8cc', rough: 0.4, metal: 0.9, kind: 'metal' }],
    [/stainless/, { colour: '#aeb2b6', rough: 0.3, metal: 0.95, kind: 'metal' }],
    [/tool_steel/, { colour: '#6a6e74', rough: 0.45, metal: 0.9, kind: 'metal' }],
    [/steel_mild|steel/, { colour: '#8a8e94', rough: 0.5, metal: 0.85, kind: 'metal' }],
    [/brass/, { colour: '#c8a040', rough: 0.35, metal: 0.95, kind: 'metal' }],
    [/bronze/, { colour: '#a8743a', rough: 0.4, metal: 0.95, kind: 'metal' }],
    [/copper/, { colour: '#c07040', rough: 0.35, metal: 0.95, kind: 'metal' }],
    [/titanium/, { colour: '#8a8c92', rough: 0.4, metal: 0.9, kind: 'metal' }],
    [/cast_iron/, { colour: '#4a4c50', rough: 0.7, metal: 0.6, kind: 'metal' }],
    [/mdf/, { colour: '#a8845a', rough: 0.9, metal: 0, kind: 'wood', grain: '#98744a' }],
    [/birch_ply|plywood|ply/, { colour: '#d4b27a', rough: 0.8, metal: 0, kind: 'wood', grain: '#b8925a' }],
    [/oak/, { colour: '#b88a4e', rough: 0.75, metal: 0, kind: 'wood', grain: '#8a622e' }],
    [/walnut/, { colour: '#6a4428', rough: 0.75, metal: 0, kind: 'wood', grain: '#4a2c18' }],
    [/maple/, { colour: '#e0c490', rough: 0.75, metal: 0, kind: 'wood', grain: '#c0a070' }],
    [/pine/, { colour: '#e0bc7c', rough: 0.8, metal: 0, kind: 'wood', grain: '#c09a58' }],
    [/beech/, { colour: '#d8aa78', rough: 0.75, metal: 0, kind: 'wood', grain: '#b8885a' }],
    [/balsa/, { colour: '#ecd8b0', rough: 0.9, metal: 0, kind: 'wood', grain: '#d4bc90' }],
    [/bamboo/, { colour: '#d8c488', rough: 0.6, metal: 0, kind: 'wood', grain: '#b8a060' }],
    [/cork/, { colour: '#b88a5a', rough: 0.95, metal: 0, kind: 'soft', grain: '#8a623a' }],
    [/veneer/, { colour: '#c8985a', rough: 0.7, metal: 0, kind: 'wood', grain: '#a8783a' }],
    [/wood|hardwood/, { colour: '#c09458', rough: 0.75, metal: 0, kind: 'wood', grain: '#a07438' }],
    [/acrylic/, { colour: '#bfe0ea', rough: 0.08, metal: 0, kind: 'glass' }],
    [/polycarbonate/, { colour: '#d8eaf0', rough: 0.1, metal: 0, kind: 'glass' }],
    [/glass/, { colour: '#bcd8dc', rough: 0.05, metal: 0, kind: 'glass' }],
    [/\bpla\b|_pla_/, { colour: '#e8e8e4', rough: 0.45, metal: 0, kind: 'plastic' }],
    [/petg/, { colour: '#7ac0d0', rough: 0.3, metal: 0, kind: 'plastic' }],
    [/abs/, { colour: '#d8d4c8', rough: 0.5, metal: 0, kind: 'plastic' }],
    [/pom/, { colour: '#f0f0ec', rough: 0.5, metal: 0, kind: 'plastic' }],
    [/hdpe/, { colour: '#e8ece8', rough: 0.55, metal: 0, kind: 'plastic' }],
    [/ptfe/, { colour: '#f4f4f0', rough: 0.55, metal: 0, kind: 'plastic' }],
    [/nylon/, { colour: '#ece4d0', rough: 0.55, metal: 0, kind: 'plastic' }],
    [/carbon/, { colour: '#1c1c20', rough: 0.35, metal: 0.2, kind: 'plastic' }],
    [/fr4/, { colour: '#6a8a3a', rough: 0.5, metal: 0, kind: 'plastic' }],
    [/fr1/, { colour: '#c8a068', rough: 0.6, metal: 0, kind: 'plastic' }],
    [/g10/, { colour: '#8ab070', rough: 0.45, metal: 0, kind: 'plastic' }],
    [/wax/, { colour: '#5a8a5a', rough: 0.6, metal: 0, kind: 'soft' }],
    [/xps/, { colour: '#e8a8c0', rough: 0.95, metal: 0, kind: 'foam' }],
    [/eva_foam/, { colour: '#2a6ac8', rough: 0.95, metal: 0, kind: 'foam' }],
    [/tooling_board|polyurethane/, { colour: '#c8a068', rough: 0.9, metal: 0, kind: 'foam' }],
    [/foam/, { colour: '#e8e0c0', rough: 0.95, metal: 0, kind: 'foam' }],
    [/rubber/, { colour: '#2a2c30', rough: 0.9, metal: 0, kind: 'soft' }],
    [/leather/, { colour: '#8a4a2a', rough: 0.7, metal: 0, kind: 'soft' }],
    [/felt/, { colour: '#6a6a78', rough: 1, metal: 0, kind: 'soft' }],
    [/fabric/, { colour: '#4a6a9a', rough: 1, metal: 0, kind: 'soft' }],
    [/slate/, { colour: '#3a3e44', rough: 0.7, metal: 0, kind: 'soft' }],
    [/tile/, { colour: '#e8e4dc', rough: 0.2, metal: 0, kind: 'glass' }],
    [/cardboard/, { colour: '#b8925a', rough: 0.95, metal: 0, kind: 'paper' }],
    [/paper|card|vellum|sticker|envelope/, { colour: '#f4f2ec', rough: 0.9, metal: 0, kind: 'paper' }],
    [/laminate/, { colour: '#2a6ac8', rough: 0.4, metal: 0, kind: 'plastic' }],
    [/vinyl/, { colour: '#e8c02a', rough: 0.3, metal: 0, kind: 'plastic' }],
    [/scrap/, { colour: '#c8c0b0', rough: 0.8, metal: 0, kind: 'wood', grain: '#a89878' }],
    [/spoon/, { colour: '#d8aa78', rough: 0.75, metal: 0, kind: 'wood', grain: '#b8885a' }],
    [/boat/, { colour: '#e0bc7c', rough: 0.8, metal: 0, kind: 'wood', grain: '#c09a58' }],
    [/phone/, { colour: '#2a2c30', rough: 0.5, metal: 0, kind: 'plastic' }],
    [/bottle/, { colour: '#6ab080', rough: 0.08, metal: 0, kind: 'glass' }],
];

function material_of(id: string): Material {
    for (const [r, m] of MATERIALS) if (r.test(id)) return m;
    return { colour: '#b8bcc0', rough: 0.5, metal: 0.5, kind: 'metal' };
}

function stock(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const id = source.id;
    const m = material_of(id);
    const y0 = -h / 2;
    const finish = mat(m.colour, m.rough, m.metal);
    const bevel = m.kind === 'metal' ? 0.0008 : m.kind === 'foam' ? 0.003 : 0.0012;
    const round = /round_bar|dowel/.test(id);
    const tube_ = /tube/.test(id);
    if (/bottle/.test(id)) {
        const R = Math.min(w, d) / 2;
        b.add(lathe([[0.0001, 0], [R * 0.95, 0], [R, 0.004], [R, h * 0.6], [R * 0.4, h * 0.82], [R * 0.4, h * 0.97], [R * 0.45, h]], 32), mat('#6ab080', 0.08, 0), 0, y0, 0, 'bottle');
        b.add(box(R * 1.1, h * 0.25, 0.0008), mat('#f2f2ee', 0.8), 0, y0 + h * 0.33, R + 0.0004, 'label');
        return b.group;
    }
    if (/spoon/.test(id)) {
        const blank = b.add(rbox(w * 0.9, h, d * 0.2, 0.002), finish, w * 0.1, y0 + h / 2, 0, 'handle_blank');
        void blank;
        b.add(new THREE.SphereGeometry(d * 0.3, 20, 14), finish, -w * 0.32, y0 + h / 2, 0, 'bowl_blank').scale.set(1.2, h / (d * 0.6), 1);
        return b.group;
    }
    if (/boat/.test(id)) { b.add(rbox(w * 0.9, h * 0.9, d * 0.5, 0.004), finish, 0, y0 + h * 0.45, 0, 'hull_block'); b.add(box(w * 0.5, h * 0.2, 0.002), mat('#15171a'), 0, y0 + h * 0.8, d * 0.26, 'plan_line'); return b.group; }
    if (/phone/.test(id)) { b.add(rbox(d * 0.5, h, w * 0.9, 0.012), finish, 0, y0 + h / 2, 0, 'case_blank'); return b.group; }
    if (/vinyl_roll/.test(id)) { const r = b.pivot('roll', 0, y0 + h * 0.5, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.6 }); b.add(cyl(h * 0.45, h * 0.45, w * 0.9, 32), finish, 0, 0, 0, 'vinyl', r).rotation.z = PI / 2; b.add(cyl(h * 0.15, h * 0.15, w * 0.95, 16), mat('cardboard'), 0, 0, 0, 'core', r).rotation.z = PI / 2; return b.group; }
    if (/envelope/.test(id)) { b.add(rbox(w * 0.95, 0.002, d * 0.9, 0.0005), finish, 0, y0 + 0.001, 0, 'envelope'); const fl = b.pivot('flap', 0, y0 + 0.002, -d * 0.1, { kind: 'hinge', axis: 'x', open_rad: -1.2, closed_rad: 0 }); b.add(box(w * 0.95, 0.0008, d * 0.4), mat('#e8e4dc', 0.9), 0, 0, -d * 0.12, 'flap_panel', fl); return b.group; }
    if (/paper_a|pad|cardboard/.test(id)) {
        const sheets = /pad/.test(id) ? 12 : 1;
        for (let i = 0; i < sheets; i++) b.add(box(w * 0.98, h / sheets * 0.92, d * 0.98), finish, 0, y0 + (i + 0.5) * (h / sheets), 0, 'sheet');
        if (/pad/.test(id)) { b.add(box(w, h * 0.12, 0.003), mat('#2a6ac8', 0.6), 0, y0 + h * 0.06, d / 2, 'binding'); const pg = b.pivot('top_page', 0, y0 + h, -d / 2, { kind: 'hinge', axis: 'x', open_rad: -1.1, closed_rad: 0 }); b.add(box(w * 0.98, 0.0004, d * 0.98), finish, 0, 0.0002, d / 2, 'page', pg); }
        if (/cardboard/.test(id)) for (let i = 0; i < 40; i++) b.add(box(w * 0.96, 0.0003, 0.0008), mat('#a07a42', 0.95), 0, y0 + h + 0.0002, -d * 0.48 + i * (d * 0.96 / 39), 'flute_line');
        return b.group;
    }
    if (round || tube_) {
        const R = Math.min(w, d) / 2;
        const sides = 48;
        if (tube_) {
            const bore = (source.bore_mm ?? 19) * 0.0005;
            b.add(lathe([[R,0],[R,h],[bore,h],[bore,0],[R,0]],sides), finish, 0, y0, 0, 'tube');
        }
        else b.add(new THREE.CylinderGeometry(R, R, h, sides), finish, 0, 0, 0, 'bar');
        if (!tube_) b.add(new THREE.CircleGeometry(R * 0.985, sides), mat(m.kind === 'wood' ? '#d8b078' : '#dcdfe2', 0.3, m.metal), 0, h / 2 + 0.0002, 0, 'cut_face').rotation.x = -PI / 2;
        if (m.kind === 'wood') for (let i = 0; i < 6; i++) b.add(new THREE.TorusGeometry(R * (0.2 + i * 0.13), 0.0004, 4, 36), mat(m.grain ?? '#8a622e', 0.8), 0, h / 2 + 0.0004, 0, 'growth_ring').rotation.x = PI / 2;
        return b.group;
    }
    // block / plate / sheet / board / planned
    b.add(rbox(w, h, d, Math.min(bevel + 0.0004, h * 0.4)), finish, 0, 0, 0, 'body');
    if (m.kind === 'wood' && !id.includes('mdf')) {
        const lines = Math.round(d / 0.005);
        for (let i=0; i<lines; ++i) {
            const z = d * ((i+0.5)/lines - 0.5);
            const points = Array.from({length: 12}, (_, j): [number,number,number] => {
                const x = j/11 - 0.5;
                const wave = Math.sin(9*x + i*0.19) + 0.3*Math.sin(16*x + i*0.79);
                const knot = Math.exp(-45*(x+0.16)**2 - 80*(z/d)**2);
                return [x*w*0.974, h/2, z + 0.0014*wave + Math.sign(z)*d*0.06*knot];
            });
            b.add(tube(points, 0.00013 + 0.00005*(i%4), 20), mat(m.grain ?? '#8a622e',0.85),0,0,0,'grain');
        }
        if (id.includes('plywood')) for (let i=1;i<7;i++) {
            b.add(box(w,h*0.047,d),mat('#86542f'),0,-h/2+i*h/7,0,'veneer').scale.set(1.0004,1,1.0004);
        }
    } else if (m.kind === 'metal') {
        const grade = id.match(/6061|7075|304|mild|copper|brass/)?.[0]?.toUpperCase();
        if (grade) {
            const scale = Math.min(d*0.015,w*0.35/(grade.length*4));
            b.add(legend(grade), mat('#36383c'),-w*0.24,h/2+0.00002,d*0.34,'grade').scale.setScalar(scale);
        }
    } else if (m.kind === 'foam') {
        for (let i = 0; i < 40; i++) b.add(new THREE.SphereGeometry(0.0016, 5, 4), mat(m.colour, 1), ((i * 37) % 100 / 100 - 0.5) * w * 0.9, h / 2, ((i * 53) % 100 / 100 - 0.5) * d * 0.9, 'cell');
    }
    if (m.kind === 'metal') {
        // supplier colour code painted on the front edge, and a stamped grade tag, so alloys differ at a glance
        const code = /7075/.test(id) ? '#c8201a' : /6061|aluminum|aluminium/.test(id) ? '#2a6ac8' : /stainless/.test(id) ? '#2a8a4a' : /mild|steel/.test(id) ? '#e8c02a' : /brass/.test(id) ? '#e8e9ea' : /copper/.test(id) ? '#8a4a2a' : '#6a2aa8';
        b.add(box(w * 0.5, Math.max(h * 0.5, 0.001), 0.0006), mat(code, 0.5), 0, 0, d / 2 + 0.0003, 'colour_code');
    }
    if ((m.kind === 'glass' || m.kind === 'plastic') && h <= 0.012) {
        const film = b.pivot('protective_film',-w*0.49,h/2+0.00007,0,{kind:'hinge',axis:'z',open_rad:0.9,closed_rad:0});
        const clear = new THREE.MeshStandardMaterial({ color: '#b7e5ef', roughness: 0.28, transparent: true, opacity: 0.18, depthWrite: false });
        b.add(box(w*0.935,0.0001,d*0.98),clear,w*0.4675,0,0,'film',film);
        b.add(box(w*0.075,0.0002,d*0.14),mat('#3474a6'),w*0.94,0.00006,d*0.38,'pull_tab',film);
    }
    return b.group;
}

function cube_part(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(w, h, d, 0.0015), mat('#e8a02a', 0.55), 0, y0 + h / 2, 0, 'part');
    for (let i = 0; i < Math.floor(h / 0.0004); i++) if (i % 6 === 0) b.add(box(w * 1.001, 0.00008, d * 1.001), mat('#c88418', 0.7), 0, y0 + i * 0.0004 + 0.0002, 0, 'layer_line');
    return b.group;
}

export const STOCK_RULES: ModelRule[] = [
    { name: 'stock', match: re(/^stock_/), build: stock, pose: { az: -30, el: 30, zoom: 1.0 } },
    { name: 'printed_part', match: re(/^printed_part/), build: cube_part, pose: { az: -30, el: 30, zoom: 1.1 } },
];
