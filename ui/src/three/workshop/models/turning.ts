// External
import * as THREE from 'three';

// Ours
import { Builder, MM, box, cyl, extrude, mat, rbox } from './kit';
import { legend } from './legend';
import type { ModelSource } from './types';

const carbide = mat('#d4a945', 0.29, 0.76);
const oxide = mat('black_oxide');
const steel = mat('steel');
type Point = [number, number];

/** ISO C, D and V profiles share an inscribed circle, not an overall length. */
function outline(angle: number): Point[] {
    if (!angle) {
        const points: Point[] = [];
        for (const a of [0, 2 * Math.PI / 3, 4 * Math.PI / 3]) {
            for (const [x, y] of [[6,-1.7],[8.6,-0.2],[8.6,0.2],[6,1.7],[6,2.4]] as Point[]) {
                points.push([x*Math.cos(a)-y*Math.sin(a), x*Math.sin(a)+y*Math.cos(a)]);
            }
        }
        return points;
    }
    const half = angle * Math.PI / 360;
    const x = 3.175 / Math.sin(half);
    const y = 3.175 / Math.cos(half);
    return [[x,0],[0,y],[-x,0],[0,-y]];
}

/** The seating hole stays open through the raised chip breaker and cutting land. */
function insert(angle: number, mounted = false): THREE.Group {
    const b = new Builder();
    const points = outline(angle);
    for (const [scale, bore, depth, base] of [[1,1.4,2.8,0],[0.74,1.72,0.32,2.8]] as const) {
        const shape = new THREE.Shape(points.map(([x,y]) => new THREE.Vector2(x*scale,y*scale)));
        const hole = new THREE.Path();
        hole.absarc(0,0,bore,0,Math.PI*2,true);
        shape.holes.push(hole);
        const geo = new THREE.ExtrudeGeometry(shape, {
            depth: depth-0.16, bevelThickness: 0.08, bevelSize: 0.08, bevelSegments: 3, curveSegments: 24,
        });
        b.add(geo.rotateX(-Math.PI/2), carbide, 0, base+0.08, 0, base ? 'chip_breaker' : 'cutting_land');
    }
    if (mounted) {
        b.add(cyl(1.34,1.34,2.82,32), steel, 0,1.41,0,'stud');
        b.add(cyl(1.57,1.3,0.55,32), oxide, 0,3.075,0,'clamp_screw');
        b.add(cyl(0.7,0.7,0.04,6), mat('#090a0d'), 0,3.36,0,'socket');
    }
    return b.group;
}

/** Turning tools use local millimetres. The pocket sits below shank height. */
export function turning(source: ModelSource): THREE.Group {
    const b = new Builder();
    b.group.scale.setScalar(MM);
    const n = source.id;
    if (n.includes('insert')) {
        b.group.add(insert(n.includes('threading') ? 0 : n.includes('vcmt') ? 35 : n.includes('dcmt') ? 55 : 80));
    } else if (n.includes('blade')) {
        const groove = n.includes('grooving');
        const length = groove ? 70 : 100;
        const profile: Point[] = [[0,0],[length-5,0],[length,11],[length-9,11],[length-11,14],[0,14]];
        b.add(extrude(profile,groove ? 3 : 2,0.12), oxide, 0,0,0,'blade');
        b.add(extrude([[0,0],[10,0],[11,3],[2,3]],3.2,0.1), carbide, length-9,11,0,'cutting_edge');
        if (groove) b.add(rbox(46,16,12,0.5), steel, 23,7,-4,'blade_holder');
    } else if (n.includes('hss')) {
        b.add(rbox(100,10,10,0.18), steel, 0,0,0,'blank');
        b.add(legend('HSS'), oxide, -32,5.02,0,'grade').scale.setScalar(0.83);
    } else {
        const bar = n.includes('boring');
        const bare = n.endsWith('_holder');
        const hand = n.includes('left') ? -1 : n.includes('right') || bar || bare ? 1 : 0;
        if (bar) b.add(cyl(6,6,104,40), steel, -52,0,0,'bar').rotation.z = Math.PI/2;
        else b.add(rbox(80,12,12,0.45), oxide, -40,0,0,'shank');
        const seat: Point[] = [[-1,-6],[8,-6],[17,-3],[17,3],[8,6],[-1,6]];
        b.add(extrude(seat,8.6,0.18).rotateX(-Math.PI/2), steel, 0,-1.5,0,'seat').rotation.y = -hand*0.19;
        if (bare) {
            b.add(cyl(1.5,1.5,0.08,24), oxide, 12,2.99,2.3,'tapped_hole');
            b.add(box(5,2.8,9), steel, 2.5,4.35,0,'shoulder');
        } else {
            const tip = insert(hand ? 80 : 35,true);
            tip.position.set(hand ? 14 : 11,2.98,hand*3.2);
            tip.rotation.y = -hand*0.55;
            b.group.add(tip);
        }
        if (!bar) b.add(legend(bare ? '12' : hand < 0 ? 'L12' : hand ? 'R12' : 'N12'), mat('aluminium'), -22,6.03,0,'mark').scale.setScalar(0.94);
    }
    return b.group;
}
