// External
import * as THREE from 'three';

// Ours
import { ground_body } from './grind';
import { Builder, MM, box, cyl, extrude, lathe, mat, rbox } from './kit';
import type { ModelSource } from './types';

const steel = mat('steel');
const dark = mat('black_oxide');
const half = Math.PI / 2;

/** Annular sections leave the shaft or die socket open. */
function ring(radius: number, bore: number, width: number): THREE.BufferGeometry {
    return lathe([[bore,0],[radius-0.4,0],[radius,0.4],[radius,width-0.4],[radius-0.4,width],[bore,width],[bore,0]],64);
}

/** Axial flutes are attached to the rotating sleeve. */
function ribs(parent: THREE.Object3D, radius: number, width: number): void {
    const geometry = box(0.7,width,0.8);
    for (let i=0; i<36; i++) {
        const a = i*Math.PI/18;
        const rib = new THREE.Mesh(geometry,steel);
        rib.position.set(radius*Math.cos(a),0,radius*Math.sin(a));
        rib.rotation.y = -a;
        parent.add(rib);
    }
}

/** Rollers share a fork, with opposite diagonal knurl directions. */
function knurl(b: Builder): void {
    b.add(rbox(86,12,12,0.5),dark,-43,0,0,'shank');
    for (const side of [-1,1]) {
        b.add(rbox(25,36,3,1),steel,6,0,side*6,'fork');
        const roll = b.pivot(side<0?'lower_roller':'upper_roller',15,side*10,0,{kind:'spin',axis:'z',per_click_rad:0.72});
        b.add(cyl(9,9,8,40),dark,0,0,0,'roller',roll).rotation.x = half;
        for (let i=0;i<36;i++) {
            const a = i*Math.PI/18;
            b.add(box(0.8,0.7,8.5),steel,9*Math.cos(a),9*Math.sin(a),0,'ridge',roll).rotation.set(side*0.34,0,a,'ZXY');
        }
        b.add(cyl(3,3,16,6),dark,15,side*10,0,'pin').rotation.x=half;
    }
}

/** Quarter-turn handle and sliding wedge on the post. */
function post(b: Builder): void {
    b.add(rbox(50,44,50,2),dark,0,22,0,'post');
    for (const x of [-14,14]) b.add(extrude([[-4,0],[4,0],[7,6],[-7,6]],42).rotateX(half),steel,x,22,25,'rail');
    b.add(box(14,32,5),steel,0,22,26,'wedge');
    const lever = b.pivot('lock',0,50,0,{kind:'spin',axis:'y',per_click_rad:half,drives:[{node:'wedge',axis:'z',min:0,max:2,per_rad:2/half}]});
    b.add(cyl(14,14,12),steel,0,0,0,'collar',lever);
    b.add(cyl(4,4,70),steel,43,0,0,'handle',lever).rotation.z=half;
    b.add(new THREE.SphereGeometry(10),dark,78,0,0,'knob',lever);
    b.add(cyl(10,10,9,6),dark,0,60,0,'nut');
}

/** Rotary stock and centres are modelled along Y and laid on the bench together. */
function axial(b: Builder, id: string): void {
    b.group.rotation.z = -half;
    if (id.endsWith('centre_drill')) {
        b.add(cyl(4,4,32),steel,0,0,0,'body');
        for (const sign of [-1,1]) {
            const tip = b.add(ground_body({radius:4,length:9,teeth:2,turns:0.14,tip:'centre'}),steel,0,sign*16,0,'pilot');
            if (sign<0) tip.rotation.x=Math.PI;
        }
    } else if (id.endsWith('tap_guide')) {
        b.add(ring(7,3,55),dark,0,0,0,'body');
        const pin = b.pivot('spring_point',0,55,0,{kind:'press',axis:'y',depth:8});
        b.add(lathe([[3,-12],[3,12],[0,18]]),steel,0,0,0,'point',pin);
    } else {
        b.add(lathe([[0,0],[7,0],[9,68],[17,70],[18,75],[18,104],[10,115],[0,115]]),steel,0,0,0,'taper');
        const sleeve = b.pivot('sleeve',0,89,0,{kind:'spin',axis:'y',per_click_rad:1,drives:[{node:'jaws',axis:'y',min:-5,max:3,per_rad:1}]});
        b.add(cyl(20,20,24),dark,0,0,0,'grip',sleeve);
        ribs(sleeve,20,22);
        const jaws = new THREE.Group();
        jaws.name='jaws';
        b.group.add(jaws);
        for (const a of [0,2.094,4.189]) b.add(cyl(3,3,18,6),dark,5*Math.cos(a),114,5*Math.sin(a),'jaw',jaws);
    }
}

/** Unmounted change wheels, each with its own bore and tooth count. */
function gears(b: Builder): void {
    for (const [x,count] of [[-45,24],[-10,36],[40,48]] as const) {
        const wheel=b.pivot('gear_'+count,x,0,0,{kind:'spin',axis:'y',per_click_rad:Math.PI*5/count});
        b.add(ring(count/2-1,5,8),steel,0,0,0,'rim',wheel);
        b.add(ring(8,5,11),dark,0,0,0,'hub',wheel);
        for (let i=0;i<count;i++) {
            const a=i*Math.PI*2/count;
            b.add(box(2.2,8,1.42),steel,count/2*Math.cos(a),4,count/2*Math.sin(a),'tooth',wheel).rotation.y=-a;
        }
    }
}

/** A captive micrometer spindle translates as its graduated drum turns. */
function stop(b: Builder): void {
    b.add(rbox(32,34,32,1),dark,0,0,0,'clamp');
    b.add(cyl(7,7,8,6),steel,0,21,0,'locknut');
    const screw=b.pivot('adjuster',0,0,0,{kind:'spin',axis:'x',per_click_rad:Math.PI,drives:[{node:'adjuster',axis:'x',min:-8,max:8,per_rad:1/Math.PI}]});
    b.add(cyl(4,4,80),steel,0,0,0,'spindle',screw).rotation.z=half;
    const drum=b.add(cyl(11,11,16),dark,34,0,0,'drum',screw);
    drum.rotation.z=-half;
    ribs(drum,11,12);
}

/** Mount stays fixed while the acrylic shield lifts around the top pin. */
function guard(b: Builder): void {
    b.add(rbox(55,12,55,2),dark,-100,0,0,'foot');
    b.add(cyl(7,7,145),steel,-100,76,0,'support');
    b.add(cyl(6,6,191),steel,-8,145,0,'axle').rotation.z=half;
    const hinge=b.pivot('shield',0,145,0,{kind:'hinge',axis:'x',closed_rad:0,open_rad:-1.55});
    b.add(rbox(170,17,18,3),dark,0,0,0,'hinge_bar',hinge);
    b.add(rbox(170,125,4,1),mat('glass'),0,-64,0,'pane',hinge);
    b.add(rbox(170,8,8,1),mat('#dc9026'),0,-125,0,'rim',hinge);
}

/** Local coordinates in millimetres. */
export function lathe_accessory(source: ModelSource): THREE.Group {
    const b=new Builder();
    b.group.scale.setScalar(MM);
    const id=source.id;
    if (id.endsWith('knurling_tool')) knurl(b);
    else if (id.endsWith('tool_post')) post(b);
    else if (id.endsWith('change_gears')) gears(b);
    else if (id.endsWith('carriage_stop')) stop(b);
    else if (id.endsWith('chip_guard')) guard(b);
    else if (id.endsWith('height_gauge')) {
        b.add(rbox(65,7,32,1),dark,0,0,0,'base');
        b.add(cyl(6,6,66),steel,-19,35,0,'column');
        const flag=b.pivot('reference',-19,54,0,{kind:'slide',axis:'y',travel:-32});
        b.add(ring(10,6,12),dark,0,-6,0,'collar',flag);
        b.add(extrude([[0,-4],[42,-4],[51,0],[0,0]],12),steel,0,0,0,'edge',flag);
    } else if (id.endsWith('die_holder')) {
        b.add(ring(20,12.5,12),steel,0,0,0,'socket');
        for (const side of [-1,1]) {
            b.add(cyl(4,4,75),steel,side*55,6,0,'handle').rotation.z=half;
            b.add(cyl(5,5,40),dark,side*74,6,0,'grip').rotation.z=half;
        }
        b.add(cyl(3,3,9,6),dark,0,6,21,'set_screw').rotation.x=half;
    } else if (id.endsWith('chuck_key')) {
        b.add(cyl(7,7,85),dark,0,0,0,'shaft').rotation.x=half;
        b.add(box(9,9,14),steel,0,0,-48,'square_drive');
        const bar=b.pivot('crossbar',0,0,33,{kind:'slide',axis:'x',travel:39});
        b.add(cyl(4,4,114),steel,0,0,0,'bar',bar).rotation.z=half;
        for (const x of [-57,57]) b.add(new THREE.SphereGeometry(6),dark,x,0,0,'cap',bar);
    } else if (id.endsWith('jaw_set')) {
        for (const z of [-19,0,19]) {
            b.add(extrude([[0,0],[45,0],[45,10],[30,10],[30,18],[15,18],[15,26],[0,26]],16,0.35),steel,0,0,z,'jaw');
            for (let x=2;x<45;x+=4) b.add(box(2,3,16),dark,x,-1.5,z,'rack');
        }
    } else if (id.endsWith('belt')) {
        b.add(ring(48,45,9),mat('rubber'),0,0,0,'belt').scale.x=1.6;
    } else axial(b,id);
    return b.group;
}
