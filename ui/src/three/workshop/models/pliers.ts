// External
import * as THREE from 'three';

// Ours
import { Builder, MM, cyl, extrude, lathe, mat } from './kit';
import type { Dims, ModelSource } from './types';

type Point = [number, number];
type Style = 'needle' | 'circlip' | 'locking' | 'cutters' | 'stripper' | 'crimper' | 'combination';

const reach: Record<Style, number> = {
    needle: 76, circlip: 55, locking: 48, cutters: 31, stripper: 52, crimper: 49, combination: 46,
};

/** Millimetre coordinates relative to the pin. The inner profile is the actual contact boundary. */
function jaw_outline(style: Style, length: number): Point[] {
    const points: Point[] = [[5,0]];
    const dies = style === 'stripper' ? [2.4,2,1.7,1.4,1.1,0.8] : style === 'crimper' ? [4,3.2,2.4] : [];
    for (const [index,r] of dies.entries()) {
        const centre = 16 + index * (style === 'stripper' ? 6 : 12);
        for (let i=0; i<=12; i++) {
            const a = i * Math.PI / 12;
            points.push([centre-r*Math.cos(a),r*Math.sin(a)]);
        }
    }
    if (style === 'circlip') return [[5,0],[length-8,0.45],[length-8,3.6],[19,6],[9,9],[4,8]];
    if (style === 'cutters') return [[5,0],[length,0],[length-4,5],[19,10],[11,11],[4,8]];
    if (style === 'combination' || style === 'locking') {
        for (let i=0; i<=16; i++) {
            const a = i*Math.PI/16;
            points.push([24-9*Math.cos(a),(style === 'locking' ? 7 : 4.5)*Math.sin(a)+0.75*(i%2)]);
        }
    }
    if (!dies.length) {
        for (let x=style === 'needle' ? 36 : 34; x<length-1; x+=1.5) points.push([x,0],[x+0.75,0.75]);
    }
    const width = style === 'crimper' ? 15 : style === 'needle' ? 1.8 : style === 'stripper' ? 9 : 6;
    points.push([length,0],[length,width],[length*0.68,style === 'needle' ? 4 : width+3],[14,11],[5,8]);
    return points;
}

/** Model one forged half in a common plane. The lap joint alone is offset through the thickness. */
function half(b: Builder, arm: THREE.Group, style: Style, length: number, height: number): void {
    const tip = reach[style];
    const steel = mat(style === 'crimper' || style === 'stripper' ? 'black_oxide' : 'steel');
    const t = height * 0.56;
    b.add(cyl(11,11,t/2,36),steel,0,0,t/4,'joint',arm).rotation.x = Math.PI/2;
    b.add(extrude(jaw_outline(style,tip),t),steel,0,0,0,'jaw',arm);
    if (style === 'circlip') {
        b.add(cyl(0.9,1.1,9,16),mat('black_oxide'),tip-4.5,1.25,0,'pin_tip',arm).rotation.z = -Math.PI/2;
    }
    if (style === 'cutters') {
        b.add(extrude([[10,0],[tip,0],[tip-3,2],[13,3]],t+0.1),mat('chrome'),0,0,0,'ground_edge',arm);
    }
    if (style === 'crimper') {
        for (const [i,color] of ['#f4cb2e','#3877ca','#df4530'].entries()) {
            b.add(cyl(2,2,t+0.2,16),mat(color),16+i*12,8,0,'die_mark',arm).rotation.x = Math.PI/2;
        }
    }
    const end = length-tip;
    const spread = style === 'circlip' ? 13 : style === 'crimper' ? 23 : 17;
    const release = style === 'locking' && arm.rotation.x !== 0;
    const heel = style === 'locking' ? end-(release ? 32 : 13) : end;
    const tang: Point[] = [[4,7],[-8,4],[-34,-8],[-heel+5,-spread+4],[-heel+5,-spread-4],[-31,-17],[-6,-9],[6,-4]];
    b.add(extrude(tang,t/2,0.35),steel,0,0,t/4,'tang',arm);
    const color = style === 'locking' ? 'aluminium' : style === 'stripper' ? '#e9ac27' :
        style === 'crimper' ? '#2564a3' : style === 'circlip' ? '#24515c' : '#c73328';
    const flare = style === 'circlip' ? 7 : style === 'locking' ? 8 : 10;
    const profile: Point[] = [[0,27],[5,27],[flare,30],[flare,34],[6.5,40],[6.3,46],
        [7,heel*0.56],[8.2,heel*0.76],[7,heel-9],[6.5,heel-4],[5,heel-1],[0,heel]];
    const grip = lathe(profile,32);
    const positions = grip.getAttribute('position');
    for (let i=0; i<positions.count; i++) {
        const along = positions.getY(i);
        const u = (along-27)/(heel-27);
        const centre = 13+(spread-13)*u+2*Math.sin(Math.PI*u);
        positions.setXYZ(i,-along,positions.getX(i)-centre,positions.getZ(i)*height/(2*flare));
    }
    grip.computeVertexNormals();
    b.add(grip,mat(color),0,0,0,'grip',arm);
    if (release) {
        const lever = b.pivot('release_lever',-69,-12,0,{
            kind:'hinge',axis:'z',closed_rad:0,open_rad:0.105,linkage:'jaws',release_only:true,
        },arm);
        b.add(extrude([[0,-3],[4,2],[-13,9],[-55,12],[-63,10],[-58,7],[-14,5]],6,0.6),
            mat('steel'),0,0,0,'release_tab',lever);
        b.add(cyl(3,3,18,24),mat('chrome'),0,0,0,'lever_pin',lever).rotation.x = Math.PI/2;
    } else if (style === 'locking') {
        b.add(cyl(4,4,19,24),mat('steel'),-end+10,-spread,0,'adjuster',arm).rotation.z = Math.PI/2;
        for (let i=0; i<5; i++) b.add(cyl(5,5,1,24),mat('chrome'),-end+1+i*1.6,-spread,0,'knurl',arm).rotation.z = Math.PI/2;
    } else {
        const band = lathe([[0,0],[6.9,0],[7.2,1.5],[6.8,3],[0,3]],32);
        band.scale(1,1,height/(2*flare));
        b.add(band,mat('rubber'),-40,-14,0,'collar',arm).rotation.z = Math.PI/2;
    }
}

/** Crossed handles and jaws turn about one rivet. Rotation around X mirrors the second forging. */
export function pliers_like(source: ModelSource, { w,h }: Dims): THREE.Group {
    const style = (Object.keys(reach) as Style[]).find(key => source.id.includes(key)) ?? 'combination';
    const b = new Builder();
    b.group.scale.setScalar(MM);
    b.group.rotation.x = -Math.PI/2;
    for (const side of [-1,1]) {
        const arm = b.pivot(side > 0 ? 'upper_jaw' : 'lower_jaw',0,0,0,{
            kind:'hinge', axis:'z', closed_rad:0, open_rad:side*0.115, linkage:'jaws',
        });
        const forging = b.pivot('forging',0,0,0,undefined,arm);
        if (side < 0) forging.rotation.x = Math.PI;
        half(b,forging,style,w/MM,h/MM);
    }
    b.add(cyl(6,6,h/MM*0.62,32),mat('chrome'),0,0,0,'rivet').rotation.x = Math.PI/2;
    b.add(cyl(3,3,h/MM*0.65,6),mat('black_oxide'),0,0,0,'socket').rotation.x = Math.PI/2;
    return b.group;
}
