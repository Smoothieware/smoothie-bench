// External
import * as THREE from 'three';

// Ours
import { Builder, MM, box, cyl, extrude, helix, lathe, mat, rbox } from './kit';
import type { Dims, ModelSource } from './types';

const PI = Math.PI;

/** A reversible nut moves the whole strap as a unit. The threaded stud stays on the table. */
function strap(b: Builder, id: string, length: number, height: number): void {
    const bridge = id.includes('bridge');
    const toe = id.includes('toe');
    const finger = id.includes('finger');
    const dark = mat('black_oxide');
    const span = length/2;
    const y = height-22;
    const down = b.pivot('strap',0,y,0);
    const lever = b.pivot('nut',0,8,0,{
        kind:'spin',axis:'y',per_click_rad:PI*0.4,
        drives:[{node:'strap',axis:'y',per_rad:1.5/(2*PI),min:0,max:6}],
    },down);
    b.add(cyl(4.3,4.3,height,32),mat('steel'),0,height/2,0,'stud');
    b.add(helix(4.5,0.5,height-2,(height-2)/1.5),mat('chrome'),0,1,0,'thread');
    b.add(lathe([[5,0],[11,0],[11,2],[5,2],[5,0]]),mat('steel'),0,6,0,'washer',down);
    b.add(lathe([[5,0],[8,0],[9.5,1.2],[9.5,7],[8,8],[5,8],[5,0]],6),mat('steel'),0,0,0,'hex',lever);
    const end = finger ? span-28 : span;
    const rear = -span;
    for (const sign of [-1,1]) {
        b.add(rbox(end-rear,12,6,1),dark,(rear+end)/2,0,sign*8.6,'rail',down);
        b.add(rbox(18,12,13,1),dark,sign<0 ? rear+9 : end-9,0,0,'slot_end',down);
    }
    if (finger) {
        b.add(extrude([[end-10,4],[end+5,4],[span,-4],[span,-10],[span-11,-10],[end,-5],[end-10,-5]],12,0.6),
            mat('steel'),0,0,0,'finger',down);
    }
    if (bridge) {
        for (const sign of [-1,1]) {
            b.add(rbox(17,y-5,23,1),dark,sign*(span-9),-(y+5)/2,0,'leg',down);
            b.add(box(18,2,24),mat('steel'),sign*(span-9),1-y,0,'foot',down);
        }
    } else if (toe) {
        b.add(rbox(12,y-4,23,1),dark,span-6,-(y+4)/2,0,'toe',down);
        for (let i=0;i<5;i++) b.add(box(1,2,23),mat('steel'),span-1-i*2.4,1-y,0,'serration',down);
        b.add(cyl(6,7,y-6,20),mat('steel'),rear+10,(y-6)/2,0,'heel');
    } else {
        const levels = finger ? 4 : 6;
        for (let i=0;i<levels;i++) {
            const step = (y-6)*(levels-i)/levels;
            b.add(box(5,step,23),mat('#415067',0.42,0.72),rear+2.5+i*5,step/2,0,'step');
        }
    }
}

/** Low-profile screw pushes a separate shoe along a fixed bed. */
function side_clamp(b: Builder): void {
    b.add(rbox(94,6,32,1),mat('black_oxide'),0,3,0,'bed');
    b.add(rbox(16,21,30,1),mat('steel'),-12,16,0,'block');
    const shoe = b.pivot('shoe',30,16,0,{kind:'slide',axis:'x',travel:-18});
    b.add(rbox(18,20,30,1),mat('#465267',0.3,0.7),0,0,0,'shoe_body',shoe);
    for (let i=0;i<7;i++) b.add(box(2,1.3,28),mat('steel'),9,i*2.5-7.5,0,'grip',shoe);
    const shaft = b.pivot('screw',0,16,0,{kind:'spin',axis:'x',per_click_rad:PI*0.4,
        drives:[{node:'shoe',axis:'x',per_rad:-2/(2*PI),min:-18,max:0},
            {node:'screw',axis:'x',per_rad:-2/(2*PI),min:-18,max:0}]});
    b.add(cyl(4,4,58,24),mat('steel'),-7,0,0,'shaft',shaft).rotation.z=PI/2;
    b.add(helix(4,0.65,56,28),mat('chrome'),-35,0,0,'thread',shaft).rotation.z=-PI/2;
    b.add(cyl(8,8,10,6),mat('steel'),-41,0,0,'head',shaft).rotation.z=PI/2;
}

/** A horizontal eccentric changes the reach of the clamping surface as the lever swings. */
function cam(b: Builder): void {
    const swing = b.pivot('cam_lever',0,0,0,{kind:'hinge',axis:'y',closed_rad:0,open_rad:PI*0.57});
    b.add(cyl(26,26,13,64),mat('#374454',0.34,0.7),4,7,0,'eccentric',swing);
    b.add(rbox(75,9,10,2),mat('steel'),-41,7,0,'lever',swing);
    b.add(rbox(43,14,16,6),mat('#c23c27'),-70,7,0,'grip',swing);
    b.add(cyl(11,11,2,36),mat('chrome'),0,14.5,0,'washer');
    b.add(cyl(8,8,8,6),mat('steel'),0,19,0,'bolt');
}

/** A hold-down with coupled handle and fork, both swinging up to release the pad. */
function toggle(b: Builder): void {
    b.add(rbox(63,5,41,1),mat('steel'),-7,2.5,0,'plate');
    for (const side of [-1,1]) {
        for (const x of [-30,16]) b.add(cyl(4,4,3,6),mat('black_oxide'),x,6,side*15,'bolt');
        b.add(extrude([[-27,5],[14,5],[9,30],[-5,35],[-24,26]],4,0.5),mat('aluminium'),0,0,side*10,'cheek');
    }
    const handle = b.pivot('handle',-19,23,0,{kind:'hinge',axis:'z',open_rad:-1.45,closed_rad:0,linkage:'toggle'});
    b.add(rbox(82,9,12,2),mat('steel'),-30,0,0,'lever',handle);
    b.add(rbox(56,15,19,6),mat('#d43b27'),-47,0,0,'grip',handle);
    const arm = b.pivot('hold_down',0,28,0,{kind:'hinge',axis:'z',open_rad:1.05,closed_rad:0,linkage:'toggle'});
    for (const sign of [-1,1]) b.add(rbox(74,11,4,1),mat('steel'),30,0,sign*5.5,'fork',arm);
    b.add(cyl(3.5,3.5,42,20),mat('steel'),56,0,0,'stud',arm);
    b.add(helix(3.6,0.48,38,24),mat('chrome'),56,-18,0,'thread',arm);
    b.add(cyl(6,6,6,6),mat('steel'),56,8,0,'adjuster',arm);
    b.add(cyl(6,11,9,24),mat('rubber'),56,-23,0,'pad',arm);
    for (const [x,y] of [[-19,23],[0,28]] as const) {
        b.add(cyl(4,4,27,24),mat('black_oxide'),x,y,0,'pin').rotation.x=PI/2;
    }
}

/** Each fixture uses a local millimetre coordinate system at table level. */
export function clamp_step(source: ModelSource, { w,h }: Dims): THREE.Group {
    const b = new Builder();
    b.group.scale.setScalar(MM);
    if (source.id.includes('toggle')) toggle(b);
    else if (source.id.includes('cam')) cam(b);
    else if (source.id.includes('side')) side_clamp(b);
    else strap(b,source.id,w/MM,h/MM);
    return b.group;
}

/** Tray of threaded studs, T nuts and graduated support blocks. */
export function clamping_kit(): THREE.Group {
    const b = new Builder();
    b.group.scale.setScalar(MM);
    b.add(rbox(180,9,110,3),mat('#c55128'),0,4.5,0,'case');
    b.add(rbox(174,6,105,2),mat('foam'),0,9,0,'liner');
    for (let i=0;i<4;i++) {
        const x = -68+i*32;
        b.add(rbox(26,7,20,0.8),mat('steel'),x,15,-32,'nut_base');
        b.add(rbox(26,7,12,0.8),mat('steel'),x,22,-32,'nut_top');
        b.add(cyl(4,4,0.3,24),mat('black_oxide'),x,25.5,-32,'bore');
        const z = i*15-6;
        b.add(cyl(4,4,105,24),mat('steel'),-28,16,z,'stud').rotation.z=PI/2;
        b.add(helix(4,0.65,104,52),mat('chrome'),-80,16,z,'thread').rotation.z=-PI/2;
        for (let j=0;j<6;j++) {
            const height = 28-4*j;
            b.add(box(7,height,18),mat('steel'),40+j*7,12+height/2,-34+i*23,'step');
        }
    }
    return b.group;
}
