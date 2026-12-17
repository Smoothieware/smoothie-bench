// External
import * as THREE from 'three';

// Ours
import { Builder, MM, box, cyl, lathe, mat, rbox, tube } from './kit';
import { legend } from './legend';
import type { Dims, ModelSource } from './types';

const PI = Math.PI;
const inks: Record<string,string> = {
    adhesive_ca_glue:'#bf382c', adhesive_pva_glue:'#df8c17', adhesive_ca_activator:'#318e73',
    adhesive_bed_adhesive_spray:'#634198', adhesive_spray_adhesive:'#b74924',
    fluids_way_oil:'#9a5526', fluids_tapping_fluid:'#c28321', fluids_cutting_oil:'#276454',
    fluids_lubricant:'#b43532', fluids_mist_fluid:'#2589af', fluids_coolant_concentrate:'#226495',
    paint_paint:'#bb392e', paint_primer:'#667992', paint_stain:'#894222', paint_varnish:'#bf7a27',
    solvent_acetone:'#844c72', solvent_release_solvent:'#388b7d',
};

/** Bend a flat printed label around the container, retaining its original outward normal. */
function wrap(g: THREE.BufferGeometry, radius: number): THREE.BufferGeometry {
    const positions = g.getAttribute('position');
    for (let i=0;i<positions.count;i++) {
        const a = positions.getX(i)/radius;
        const r = radius+positions.getZ(i);
        positions.setXYZ(i,r*Math.sin(a),positions.getY(i),r*Math.cos(a));
    }
    g.computeVertexNormals();
    return g;
}

/** Shared artwork, sized to fit either a round bottle or flat jug face. */
function label(b: Builder, source: ModelSource, width: number, height: number, radius: number, flat=false): void {
    const ink = mat(inks[source.id] ?? '#28589a');
    const words = source.name.toUpperCase().split(' ');
    const panel = b.pivot('label',0,height*0.52,flat ? radius+0.2 : 0);
    if (!flat) panel.rotation.y=-PI/7;
    const surface = (g: THREE.BufferGeometry): THREE.BufferGeometry => flat ? g : wrap(g,radius);
    const page = (widthRatio:number, heightRatio:number, offset:number): THREE.BufferGeometry =>
        surface(new THREE.PlaneGeometry(width*widthRatio,height*heightRatio,24,1).translate(0,0,offset));
    b.add(page(1,0.82,0.25),mat('paper'),0,0,0,'paper',panel);
    for (const sign of [-1,1]) {
        b.add(page(1,sign<0 ? 0.1 : 0.16,0.42),ink,0,sign*height*0.32,0,'stripe',panel);
    }
    const size = Math.min(height*0.42/(words.length*7),width*0.85/(4*Math.max(...words.map(s=>s.length))));
    for (const [i,word] of words.entries()) {
        const g=legend(word).clone().rotateX(PI/2).scale(size,size,size).translate(0,0,0.55);
        b.add(surface(g),mat('abs_black'),0,((words.length-1)/2-i)*size*7,0,'name',panel);
    }
}

/** Cap rides on a short threaded neck and stops before leaving the bottle. */
function closure(b: Builder, y: number, r: number, height: number, color:string): void {
    b.add(cyl(0.82*r,0.82*r,height*0.91,30),mat('white_plastic'),0,y+height*0.455,0,'neck');
    const cap=b.pivot('cap',0,y,0,{kind:'spin',axis:'y',per_click_rad:PI/5,
        drives:[{node:'cap',axis:'y',per_rad:height/(5*PI),min:0,max:height*0.8}]});
    b.add(cyl(r,r,height,40),mat(color),0,height/2,0,'lid',cap);
    for (let i=0;i<24;i++) {
        const a=i*PI/12;
        b.add(box(r*0.08,height*0.83,r*0.09),mat(color),r*Math.sin(a),height/2,r*Math.cos(a),'rib',cap).rotation.y=a;
    }
}

/** Rim, recessed lid and folding wire bail on the metal tins. */
function tin(b: Builder, source:ModelSource, radius:number, height:number): void {
    const r=radius-3;
    b.add(lathe([[0,0],[r,0],[r,height-4],[r-2,height-4],[r-2,2],[0,2]]),mat('steel'),0,0,0,'can');
    for (const y of [2,height-5]) b.add(new THREE.TorusGeometry(r,1.9,8,48),mat('chrome'),0,y,0,'rim').rotation.x=PI/2;
    const lid=b.pivot('lid',0,height-4,0,{kind:'slide',axis:'y',travel:height*0.16});
    b.add(cyl(r-1,r-1,3,44),mat('aluminium'),0,0,0,'lid_disc',lid);
    b.add(cyl(r-6,r-6,1,44),mat(inks[source.id]!),0,1.6,0,'swatch',lid);
    for (const sign of [-1,1]) b.add(cyl(4,4,4,20),mat('steel'),sign*r,height*0.74,0,'pivot').rotation.z=PI/2;
    const bail=b.pivot('handle',0,height*0.74,0,{kind:'hinge',axis:'x',open_rad:PI/2,closed_rad:0});
    b.add(new THREE.TorusGeometry(r+1.5,1.5,8,48,PI),mat('chrome'),0,0,0,'wire',bail).rotation.x=-PI/2;
    label(b,source,r*2.35,height*0.87,r);
}

/** Two linked plungers share a thumb pad. */
function epoxy(b:Builder):void {
    const plunger=b.pivot('plunger',0,144,0,{kind:'slide',axis:'y',travel:-29});
    b.add(rbox(46,5,21,2),mat('abs_black'),0,0,0,'pad',plunger);
    for (const sign of [-1,1]) {
        const x=sign*11;
        b.add(cyl(10.5,10.5,85,32),mat('glass'),x,66,0,'barrel');
        b.add(cyl(9,9,47,24),mat(sign<0 ? '#d3922b':'#eee9d9'),x,47,0,'resin');
        b.add(cyl(6,6,73,18),mat('abs_black'),x,-37,0,'piston',plunger);
        b.add(cyl(7,3,23,20),mat('white_plastic'),x,12,0,'tip');
    }
    b.add(rbox(51,4,24,1),mat('abs_grey'),0,108,0,'finger_stop');
}

/** Match the exact catalogue family before interpreting individual words such as glue or spray. */
export function liquid(source:ModelSource,{w,h,d}:Dims):THREE.Group {
    const b=new Builder();
    b.group.scale.setScalar(MM);
    const id=source.id;
    const height=h/MM;
    const width=w/MM;
    const depth=d/MM;
    const r=Math.min(width,depth)/2;
    const ink=inks[id] ?? '#28589a';
    if (id==='adhesive_hot_glue_sticks') {
        for (let i=0;i<8;i++) {
            b.add(cyl(5.5,5.5,width,24),mat('#e1e2d9',0.32),0,5.5+11*Math.floor(i/4),(i%4-1.5)*11.5,'stick').rotation.z=PI/2;
        }
        b.add(rbox(63,24,48,5),mat('#235b97'),0,11,0,'sleeve');
        b.add(legend('HOT MELT'),mat('paper'),0,23.2,0,'label').scale.setScalar(1.7);
    } else if (id==='adhesive_glue_stick') {
        b.add(cyl(r,r,70,32),mat('#2868ac'),0,41,0,'barrel');
        const base=b.pivot('twist_base',0,3,0,{kind:'spin',axis:'y',per_click_rad:PI/5,
            drives:[{node:'glue',axis:'y',per_rad:1,min:0,max:12}]});
        b.add(cyl(r,r,6,20),mat('abs_black'),0,0,0,'dial',base);
        b.add(cyl(r*0.84,r*0.84,20,24),mat('paper'),0,73,0,'glue');
        const cap=b.pivot('cover',0,76,0,{kind:'slide',axis:'y',travel:28});
        b.add(lathe([[r-1,0],[r,0],[r,20],[r-2,22],[0,22],[0,21],[r-1,20],[r-1,0]]),mat('white_plastic'),0,0,0,'cap',cap);
        label(b,source,r*2.15,73,r);
    } else if (id==='adhesive_epoxy') epoxy(b);
    else if (id==='adhesive_glue_sheets') {
        for (let i=0;i<5;i++) b.add(box(width-6,0.95,depth-6),mat(i%2 ? '#f2c65a':'paper'),i,0.5+i,i,'sheet');
        const corner=b.pivot('backing',0,5,-depth/2,{kind:'hinge',axis:'x',open_rad:-0.6,closed_rad:0});
        b.add(box(width-6,0.1,depth-6),mat('#f3d9a8'),0,0,depth/2,'liner',corner);
    } else if (id==='solvent_wipes') {
        b.add(rbox(width,46,depth,18),mat('#458799'),0,23,0,'pack');
        b.add(rbox(88,5,51,2),mat('abs_black'),0,46,0,'opening');
        const lid=b.pivot('flap',0,49,-26,{kind:'hinge',axis:'x',open_rad:-1.6,closed_rad:0});
        b.add(rbox(95,6,55,2),mat('paper'),0,3,26,'cover',lid);
        b.add(legend('WIPES'),mat('abs_black'),0,6.1,26,'name',lid).scale.setScalar(3);
    } else if (id==='paint_vinyl_roll') {
        const roll=b.pivot('roll',0,37,0,{kind:'spin',axis:'x',per_click_rad:0.2});
        b.add(lathe([[21,0],[37,0],[37,width],[21,width],[21,0]]),mat('#e2a632'),width/2,0,0,'vinyl',roll).rotation.z=PI/2;
        b.add(lathe([[18,0],[21,0],[21,width],[18,width],[18,0]]),mat('cardboard'),width/2,0,0,'core',roll).rotation.z=PI/2;
        b.add(box(width,0.5,4),mat('#e8c14b'),0,37,0,'lip',roll);
    } else if (id.startsWith('paint_')) tin(b,source,r,height);
    else if (id.endsWith('activator') || id.includes('spray')) {
        b.add(lathe([[0,0],[r-1,0],[r,3],[r,height*0.8],[r*0.9,height*0.84],[r*0.44,height*0.88],[0,height*0.88]]),
            mat('aluminium'),0,0,0,'aerosol');
        b.add(cyl(r*0.42,r*0.42,5,32),mat('steel'),0,height*0.88,0,'valve');
        const actuator=b.pivot('sprayer',0,height*0.89,0,{kind:'press',axis:'y',depth:3});
        b.add(cyl(8,8,13,24),mat(ink),0,7,0,'button',actuator);
        b.add(cyl(2,2,4,12),mat('black_oxide'),0,7,7,'orifice',actuator).rotation.x=PI/2;
        label(b,source,r*2.28,height*0.82,r);
    } else if (id.startsWith('fluids_')) {
        const jug=id.includes('coolant');
        const y=height*(jug ? 0.7 : 0.76);
        b.add(rbox(width,y,depth,9),mat(ink),0,y/2,0,'bottle');
        const x=jug ? -width*0.25 : 0;
        b.add(cyl(r*0.45,r*0.67,height*0.11,28),mat(ink),x,y+height*0.045,0,'spout');
        if (jug) b.add(tube([[0,y-3,0],[0,y+26,0],[width*0.35,y+26,0],[width*0.4,y-4,0]],8),mat(ink),0,0,0,'handle');
        const start=b.group.children.length;
        closure(b,y+height*0.1,r*0.5,height*0.13,'abs_black');
        for (const part of b.group.children.slice(start)) part.position.x=x;
        label(b,source,width*0.78,y,depth/2,true);
    } else {
        const glue=id.startsWith('adhesive');
        const top=glue ? height*0.62 : height*0.8;
        b.add(lathe([[0,0],[r-2,0],[r,4],[r,top],[r*0.85,top+5],[r*0.4,top+11],[0,top+11]]),
            mat('white_plastic'),0,0,0,'bottle');
        if (glue) {
            b.add(cyl(2,r*0.4,height-top-19,28),mat(ink),0,(height+top+3)/2,0,'applicator');
            closure(b,height-8,3,8,'abs_black');
        } else closure(b,top+10,r*0.46,height-top-11,ink);
        label(b,source,r*2.15,top,r);
    }
    return b.group;
}

/** Roll lies on its side with a hollow fibre core. The free edge starts tangent to the winding. */
export function tape(source:ModelSource,{w,h}:Dims):THREE.Group {
    const b=new Builder();
    const id=source.id;
    const color=id.includes('painter') ? '#4482c1' : id.includes('polyimide') ? '#bd621c' :
        id.includes('aluminium') ? 'aluminium' : id.includes('pei') ? '#e2b341' : id.includes('transfer') ? '#efce83' : '#f5f2e8';
    const r=w*0.48;
    const inner=r*(id.includes('transfer') ? 0.72 : 0.61);
    const wheel=b.pivot('roll',0,0,0,{kind:'spin',axis:'y',per_click_rad:0.24});
    b.add(lathe([[inner,0],[r,0],[r,h],[inner,h],[inner,0]],72),mat(color),0,0,0,'tape',wheel);
    b.add(lathe([[inner-0.002,0],[inner,0],[inner,h],[inner-0.002,h],[inner-0.002,0]],56),mat('cardboard'),0,0,0,'core',wheel);
    for (let i=1;i<6;i++) {
        const radius=inner+(r-inner)*i/6;
        b.add(lathe([[radius,h],[radius+0.00012,h]],64),mat('#8e846d'),0,0,0,'winding',wheel);
    }
    b.add(box(r*0.92,h,0.0006),mat(color),-r*0.46,h/2,r,'tail',wheel);
    if (id.includes('double') || id.includes('transfer')) {
        const tab=b.pivot('liner',-r*0.34,h/2,r+0.0004,{kind:'hinge',axis:'y',open_rad:0.99,closed_rad:0},wheel);
        b.add(box(r*0.58,h,0.0003),mat(id.includes('double') ? '#a64c38':'paper'),-r*0.29,0,0,'backing',tab);
        tab.rotation.y=0.22;
    }
    return b.group;
}
