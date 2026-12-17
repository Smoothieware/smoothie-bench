// External
import * as THREE from 'three';

// Ours
import { Builder, MM, box, cyl, lathe, mat, rbox, tube } from './kit';
import { legend } from './legend';
import type { Dims, ModelSource } from './types';

const PI = Math.PI;
const PITCH = 4;

/** Hollow cross-section about the depth axis, including both annular faces. */
function ring(inner: number, outer: number, depth: number): THREE.BufferGeometry {
    const z = depth/2;
    return lathe([[inner,-z],[outer,-z],[outer,z],[inner,z],[inner,-z]],72).rotateX(PI/2);
}

/** The shaft is parallel to the catalogue's short dimension. Leave it clear through both cheeks. */
function wound_reel(b: Builder, source: ModelSource, depth: number): void {
    const label = source.name.toUpperCase().replace('REEL','').replace('RESISTOR','R').replace('CAPACITOR','C')
        .replace('DIODE','').trim().replace(/ +/g,' ');
    const wheel = b.pivot('reel',0,0,0,{ kind:'spin',axis:'z',per_click_rad:-PITCH/(5*76) });
    const plastic = mat('#36495c',0.42);
    const paper = mat(/SOT|SOIC|SOD/.test(label) ? '#35323a' : '#e3dabe');
    b.add(ring(6.5,29,depth),plastic,0,0,0,'hub',wheel);
    b.add(ring(29,76,depth-4),paper,0,0,0,'carrier',wheel);
    for (const sign of [-1,1]) {
        const z = sign*(depth/2-0.8);
        b.add(ring(78,90,1.6),plastic,0,0,z,'rim',wheel);
        for (let i=0; i<6; i++) {
            const a = i*PI/3;
            const spoke = b.add(rbox(55,10,1.6,0.65),plastic,53*Math.cos(a),53*Math.sin(a),z,'spoke',wheel);
            spoke.rotation.z = a;
            b.add(cyl(2,2,1.8,12),mat('abs_black'),22*Math.cos(a),22*Math.sin(a),z,'socket',wheel).rotation.x = PI/2;
        }
        for (const r of [36,44,52,60,68,74]) b.add(ring(r,r+0.38,0.2),mat('#897e6b'),0,0,sign*(depth/2-1.93),'layer',wheel);
    }
    const card = b.add(rbox(74,24,0.7,0.3),mat('paper'),0,48,depth/2+0.35,'label',wheel);
    const text = b.add(legend(label),mat('abs_black'),0,2,0.4,'package',card);
    text.scale.setScalar(Math.min(2.4,17/label.length));
    text.rotation.x = PI/2;
    for (let i=0; i<30; i++) {
        b.add(box(0.55+(i*7%5)*0.27,3,0.1),mat('abs_black'),i*2-29,-8,0.4,'barcode',card);
    }
    const count = Math.round(2*PI*76/PITCH);
    for (let i=0; i<count; i++) {
        const a = 2*PI*i/count;
        const pocket = b.add(box(2.7,0.5,depth-8),mat('#181b21'),76*Math.sin(a),76*Math.cos(a),-1,'pocket',wheel);
        pocket.rotation.z = -a;
        b.add(box(1.3,0.2,depth-9),mat(label.startsWith('C') ? '#b88455' : label.startsWith('LED') ? '#e5c347' : 'steel'),0,0.28,0,'part',pocket);
    }
}

/** A carrier advances in whole pitches. The backing and every pocket share the moving frame. */
function carrier(b: Builder, width: number, count: number, connector = false): THREE.Group {
    const tape = b.pivot('carrier_tape',0,0,0);
    const pitch = width > 8 ? 8 : PITCH;
    const length = count*pitch;
    b.add(box(length,0.6,width),mat('#d6c69d'),0,0,0,'backing',tape);
    for (let i=0; i<length/PITCH; i++) {
        b.add(cyl(0.73,0.73,0.08,10),mat('abs_black'),(i+0.5)*PITCH-length/2,0.32,width/2-1.7,'index',tape);
    }
    for (let i=0; i<count; i++) {
        const x = (i+0.5)*pitch-length/2;
        b.add(box(pitch*0.82,0.33,width-4),mat('#766d56'),x,0.44,-1,'pocket',tape);
        b.add(box(pitch*0.62,connector ? 5 : 1,width-6),mat(connector ? 'white_plastic' : 'abs_black'),x,connector ? 3 : 1,-1,'package',tape);
        for (const sign of [-1,1]) {
            b.add(box(0.65,0.8,width-6),mat('steel'),x+sign*pitch*0.32,1,-1,'contact',tape);
        }
    }
    return tape;
}

/** Fixture with a recessed, removable matrix tray. */
function tray(b: Builder, feeder: boolean): void {
    if (feeder) {
        b.add(rbox(162,8,106,2),mat('aluminium'),0,4,0,'base');
        for (const sign of [-1,1]) {
            b.add(rbox(7,8,92,1),mat('black_oxide'),sign*72,11,0,'guide');
            for (const z of [-38,38]) b.add(cyl(2.4,2.4,2,6),mat('steel'),sign*72,15,z,'bolt');
        }
    }
    const deck = b.pivot('component_tray',0,feeder ? 8 : 0,0,feeder ? { kind:'slide',axis:'z',travel:40 } : undefined);
    b.add(rbox(136,3,90,1),mat('#242938'),0,1.5,0,'plate',deck);
    for (let i=-3;i<=3;i++) b.add(box(2,5,90),mat('#384156'),22*i,5.5,0,'partition',deck);
    for (let i=-2;i<=2;i++) b.add(box(134,5,2),mat('#384156'),0,5.5,22*i,'partition',deck);
    for (let i=0;i<24;i++) {
        const chip = b.add(box(13,2.6,13),mat('abs_black'),(i%6-2.5)*22,4.6,(Math.floor(i/6)-1.5)*22,'chip',deck);
        b.add(cyl(0.8,0.8,0.15,10),mat('abs_grey'),-4.5,1.31,-4.5,'pin_one',chip);
        for (const side of [-1,1]) {
            b.add(box(16,0.45,11),mat('steel'),0,-1,0,'leads',chip).rotation.y = side<0 ? PI/2 : 0;
        }
    }
}

/** A scroll track climbs from the centre of the bowl to the exit rail. */
function bowl(b: Builder): void {
    b.add(cyl(53,59,39,48),mat('#314665'),0,19.5,0,'base');
    for (let i=0;i<6;i++) {
        const a = i*PI/3;
        b.add(box(10,18,8),mat('black_oxide'),42*Math.sin(a),45,42*Math.cos(a),'spring').rotation.z = 0.3;
    }
    const track = b.pivot('bowl',0,53,0,{kind:'press',axis:'y',depth:1.5});
    b.add(lathe([[0,0],[59,0],[70,39],[66,39],[56,4],[0,4]],56),mat('aluminium'),0,0,0,'hopper',track);
    const path: [number,number,number][] = [];
    for (let i=0;i<=100;i++) {
        const a = i*PI/25;
        const r = 28+0.32*i;
        path.push([r*Math.sin(a),4+i*0.31,r*Math.cos(a)]);
    }
    b.add(tube(path,3,128),mat('steel'),0,0,0,'feed_path',track);
    b.add(box(126,4,10),mat('steel'),62,36,60,'exit',track);
    for (let i=0;i<12;i++) b.add(box(5,2,4),mat('abs_black'),5+i*10,39,60,'part',track);
}

/** Index wheel and tape share a finite feed stroke using the same screw drive as the vise. */
function feeder(b: Builder, source: ModelSource, length: number, width: number): void {
    const strip = source.id.includes('strip');
    const drag = source.id.includes('drag');
    const power = source.id.includes('powered');
    const height = strip ? 6 : drag ? 12 : 32;
    const span = length/2;
    const paint = mat(power ? '#315dac' : drag ? '#b7782e' : '#384457');
    b.add(rbox(length,height,width+5,1.5),paint,0,height/2,0,'chassis');
    for (const sign of [-1,1]) {
        b.add(box(length,3,2),mat('aluminium'),0,height+1.5,sign*(width/2+1.3),'guide');
        for (const x of [-span+6,span-6]) b.add(cyl(1,1,1,6),mat('black_oxide'),x,height+3,sign*(width/2+1.3),'bolt');
    }
    const pitch = width>8 ? 8 : PITCH;
    const tape = carrier(b,width,Math.floor((length-24)/pitch));
    tape.position.set(-12,height+0.32,0);
    if (strip || drag) {
        tape.userData.mech = {kind:'slide',axis:'x',travel:24};
        if (drag) {
            const latch = b.pivot('drag_pawl',12,height+3,0,{kind:'hinge',axis:'z',open_rad:-0.8,closed_rad:0});
            b.add(rbox(35,3,width+4,1),mat('steel'),-16,1,0,'pawl',latch);
        }
        return;
    }
    const rim = b.pivot('advance_wheel',-30,20,width/2+5,{
        kind:'spin',axis:'z',per_click_rad:-pitch/60,
        drives:[{node:'carrier_tape',axis:'x',per_rad:-12,min:0,max:24}],
    });
    b.add(cyl(12,12,4,36),mat('black_oxide'),0,0,0,'wheel',rim).rotation.x = PI/2;
    b.add(cyl(4,4,5,6),mat('brass'),0,0,0,'nut',rim).rotation.x = PI/2;
    for (let i=0;i<12;i++) {
        const a = i*PI/6;
        b.add(box(2,3,4.1),mat('steel'),12*Math.sin(a),12*Math.cos(a),0,'tooth',rim).rotation.z = -a;
    }
    const guard = b.pivot('tape_cover',22,height+3,-width/2-1,{kind:'hinge',axis:'x',open_rad:-1.35,closed_rad:0});
    b.add(rbox(44,2,width+4,0.7),mat('aluminium'),0,1,width/2+1,'cover',guard);
    const mark = b.add(legend(power ? 'AUTO' : width+' MM'),mat('abs_black'),0,2.03,width/2+1,'width',guard);
    mark.scale.setScalar(1.45);
    if (power) {
        b.add(cyl(11,11,33,32),mat('steel'),-30,20,-width/2-9,'motor').rotation.x = PI/2;
        b.add(box(18,9,6),mat('abs_black'),34,11,width/2+5,'socket');
    } else {
        for (let i=0;i<5;i++) b.add(box(2,12,0.4),mat('abs_black'),12+5*i,16,width/2+2.55,'vent');
    }
}

/** Native catalogue dimensions converted once to millimetres for tape and package spacing. */
export function component_supply(source: ModelSource, { w,d }: Dims): THREE.Group {
    const b = new Builder();
    b.group.scale.setScalar(MM);
    const name = source.name.toLowerCase();
    const is_feeder = source.id.startsWith('pnp_feeder');
    if (name.includes('tray')) tray(b,is_feeder);
    else if (!is_feeder && name.includes('strip')) carrier(b,d/MM,20,name.includes('connector'));
    else if (!is_feeder) wound_reel(b,source,d/MM);
    else if (name.includes('vibratory')) bowl(b);
    else if (name.includes('tube')) {
        b.add(rbox(235,6,32,1.2),mat('steel'),0,3,0,'base');
        const parts = b.pivot('component_row',-14,10,0,{kind:'slide',axis:'x',travel:28});
        for (let i=0;i<20;i++) b.add(box(8,6,12),mat('abs_black'),(i-9.5)*10,0,0,'chip',parts);
        for (const sign of [-1,1]) b.add(box(206,13,2),mat('glass'),-10,12,sign*8,'side');
        b.add(box(206,2,18),mat('glass'),-10,19,0,'tube');
        b.add(box(21,8,16),mat('#2a5390'),106,10,0,'pickup');
    } else feeder(b,source,w/MM,Number(name.match(/(\d+) mm/)?.[1] ?? 8));
    return b.group;
}
