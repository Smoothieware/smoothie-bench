// External
import * as THREE from 'three';

// Ours
import { Builder, MM, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import { legend } from './legend';
import type { Dims, ModelSource } from './types';

const PI = Math.PI;
type Point = [number,number];

/** Turn the pen along X with its writing end towards the right. */
function profile(b: Builder, points: Point[], finish: string, name: string, parent = b.group): void {
    b.add(lathe(points,32),mat(finish),0,0,0,name,parent).rotation.z=-PI/2;
}

/** Artwork faces the player, with the printed width on the upper side of the barrel. */
function barrel_mark(b: Builder, words: string, r: number, x: number): void {
    const size = Math.min(1.05,r*0.22,66/(words.length*4));
    const page = b.add(rbox(size*(words.length*4+4),0.45,size*7,0.2),mat('paper'),x,r*0.82,r*0.46,'label');
    page.rotation.x=PI/6;
    b.add(legend(words),mat('abs_black'),0,0.25,0,'mark',page).scale.setScalar(size);
}

/** Writing instruments use the ink colour from the same catalogue variant as the plotter tool. */
export function pen(source: ModelSource): THREE.Group {
    const b=new Builder();
    b.group.scale.setScalar(MM);
    const id=source.id;
    const ink=source.visual.color;
    if (id==='pen_chalk') {
        profile(b,[[0,0],[5,0],[5,85],[2,91],[0,91]],ink,'chalk');
        return b.group;
    }
    if (id==='pen_pencil') {
        b.add(cyl(4,4,126,6),mat('#d69520'),63,0,0,'hex_barrel').rotation.z=PI/2;
        profile(b,[[0,126],[3.5,126],[1,141],[0,141]],'wood','sharpening');
        profile(b,[[1,140],[0.35,145],[0,145]],ink,'graphite');
        profile(b,[[4,-1],[4,7],[0,7]],'aluminium','ferrule');
        profile(b,[[0,-5],[3.5,-5],[3.5,0]],'#c87571','eraser');
        return b.group;
    }
    const fine=id.includes('fineliner');
    const technical=id.includes('technical');
    const fountain=id.includes('fountain');
    const brush=id.includes('brush');
    const marker=id.includes('marker');
    const mechanical=id.includes('mechanical');
    const click=mechanical || id.includes('ballpoint') || id.includes('gel');
    const r=marker ? 6 : fountain ? 5.3 : mechanical ? 4 : 4.6;
    const finish=technical ? '#4a5368' : fine ? '#c9b8a1' : id.includes('metallic') ? 'aluminium' :
        mechanical ? '#a84a29' : marker ? 'white_plastic' : ink;
    profile(b,[[0,0],[r-1,0],[r,2],[r,108],[r*0.93,110],[r*0.88,126],[0,126]],finish,'barrel');
    profile(b,[[r,5],[r+0.15,5],[r+0.15,9],[r,9]],ink,'colour_band');
    const clip=b.pivot('clip',14,r,0,{kind:'hinge',axis:'z',open_rad:0.21,closed_rad:0});
    b.add(tube([[0,-1,0],[0,1.1,0],[3,1.55,0],[31,1.25,0],[33,0,0]],0.68,22),mat('chrome'),0,0,0,'spring',clip);
    const nib=b.pivot('nib',0,0,0,click ? {kind:'slide',axis:'x',travel:-4.3} : undefined);
    if (click) {
        const button=b.pivot('button',0,0,0,{kind:'press',axis:'x',depth:-2.7,toggle_slide:'nib'});
        profile(b,[[0,-8],[2.5,-8],[2.5,0],[0,0]],'chrome','plunger',button);
        for (let i=0;i<8;i++) profile(b,[[r,105+i*2.7],[r+0.14,105+i*2.7],[r+0.14,106+i*2.7],[r,106+i*2.7]],
            mechanical ? 'steel' : 'rubber','rib');
        profile(b,[[r*0.9,126],[1.3,136],[0.65,136]],'chrome','cone');
        profile(b,[[0.61,132],[0.61,139],[0.25,140],[0,140]],ink,'point',nib);
    } else if (fountain) {
        profile(b,[[r,104],[r,107],[r*0.95,107]],'brass','ring');
        b.add(extrude([[124,-2.4],[133,-3.6],[148,0],[133,3.6],[124,2.4]],1.3,0.15),
            mat('brass'),0,0,0,'gold_nib').rotation.x=-PI/2;
        b.add(box(14,0.3,0.22),mat('abs_black'),140,0.68,0,'split');
        b.add(cyl(0.9,0.9,0.3,16),mat(ink),133,0.67,0,'vent');
    } else if (marker) {
        profile(b,[[r,116],[r,126],[3,132],[0,132]],ink,'collar');
        if (brush) profile(b,[[2.5,131],[2.7,135],[1.7,140],[0.08,148]],ink,'brush');
        else b.add(extrude([[131,-1.8],[141,-1.8],[138,1.8],[131,1.8]],3.1,0.25),mat(ink),0,0,0,'chisel_tip');
        barrel_mark(b,source.name.toUpperCase(),r,67);
    } else {
        const width=Number(source.name.match(/([0-9.]+) mm/)?.[1] ?? (technical ? 0.25 : id.includes('white') ? 0.8 : 0.7));
        const size=width.toString();
        profile(b,[[r*0.88,126],[2.7,129],[1.1,135],[0,135]],technical ? '#cc7728':'black_oxide','collar');
        profile(b,[[0.6,135],[0.53,139],[0,139]],'steel','sleeve');
        profile(b,[[width/2,139],[width/2,141],[0,141]],ink,'point');
        barrel_mark(b,(fine ? 'FINE ' : technical ? 'TECH ' : 'INK ')+size,r,69);
        if (fine) for (let i=0;i<Math.round(width*10);i++) {
            profile(b,[[r,95+i*1.6],[r+0.08,95+i*1.6],[r+0.08,96+i*1.6],[r,96+i*1.6]],ink,'width_band');
        }
    }
    return b.group;
}

/** Hinged case with individually liftable instruments, aligned in the long direction. */
export function pen_set(source: ModelSource, {w,d}:Dims): THREE.Group {
    const b=new Builder();
    b.group.scale.setScalar(MM);
    const metal=source.id.includes('metallic');
    const brush=source.id.includes('brush');
    const width=w/MM;
    const depth=d/MM;
    const r=brush ? 6 : metal ? 5.8 : 4.6;
    b.add(rbox(width,7,depth,3),mat('#263449'),0,3.5,0,'tray');
    const colors=metal ? ['#d7c8a9','#c08348','#eab850','#8a7353','#ac7064','#9d829c','#718794','#a7aaad'] :
        ['#de4e4c','#ed873c','#e7b72b','#588f42','#299790','#2b5b95','#724f97','#232324'];
    for (const [i,color] of colors.entries()) {
        const body=b.pivot('pen_'+i,-width/2+8,7+r,(i-3.5)*(depth-10)/8,{kind:'slide',axis:'y',travel:17});
        profile(b,[[0,0],[r,0],[r,121],[r*0.58,130],[0,130]],metal ? 'aluminium' : brush ? '#deddd6' : color,'body',body);
        profile(b,[[0,0],[r+0.3,0],[r+0.3,27],[r,28]],color,'cap',body);
        profile(b,[[r,116],[r,122],[2,130],[0,130]],color,'collar',body);
        profile(b,[[brush ? 2 : 0.65,130],[0.25,brush ? 146 : 136]],color,'point',body);
    }
    const lid=b.pivot('cover',0,9+r*2,-depth/2,{kind:'hinge',axis:'x',open_rad:-1.85,closed_rad:0});
    b.add(rbox(width,2,depth,0.8),mat('glass'),0,1,depth/2,'window',lid);
    b.add(rbox(33,5,4,1),mat('steel'),0,0,depth-2,'catch',lid);
    return b.group;
}

/** Card and vinyl accessories. The two forks support the axle independently of the rolling disc. */
export function knife_part(source:ModelSource):THREE.Group {
    const b=new Builder();
    b.group.scale.setScalar(MM);
    const id=source.id;
    if (id.includes('squeegee')) {
        b.add(rbox(108,3,69,1.3),mat('#3578a7'),0,0,0,'card');
        for (const z of [-10,10]) b.add(rbox(102,6,5,2),mat('#285680'),0,0,z,'rib');
        b.add(rbox(108,5,12,1.5),mat('foam'),0,0,31,'felt');
    } else if (id.includes('blades')) {
        b.add(rbox(64,5,42,2),mat('#273340'),0,0,0,'case');
        for (let i=0;i<3;i++) {
            const blade=b.pivot('blade_'+i,-25,3,13*(i-1),{kind:'slide',axis:'x',travel:20});
            b.add(extrude([[0,0],[43,0],[53,10],[9,10]],0.65,0.1),mat('steel'),0,0,5,'blade',blade).rotation.x=-PI/2;
            b.add(box(43,0.7,0.7),mat('chrome'),21.5,0,5,'edge',blade);
        }
    } else if (id.includes('creasing')) {
        profile(b,[[0,0],[5,0],[9,7],[9,95],[6,112],[0,112]],'wood','grip');
        profile(b,[[7,105],[7,120],[0,120]],'brass','ferrule');
        for (const sign of [-1,1]) b.add(rbox(35,9,3,1),mat('steel'),132,0,sign*4,'fork');
        const wheel=b.pivot('wheel',145,0,0,{kind:'spin',axis:'z',per_click_rad:0.4});
        b.add(lathe([[2,-2],[12,-2],[15,-0.5],[15,0.5],[12,2],[2,2],[2,-2]]),mat('steel'),0,0,0,'disc',wheel).rotation.x=PI/2;
        b.add(cyl(2,2,12,16),mat('brass'),145,0,0,'pin').rotation.x=PI/2;
        for (let i=0;i<6;i++) b.add(cyl(1.4,1.4,4.2,12),mat('black_oxide'),9*Math.cos(i*PI/3),9*Math.sin(i*PI/3),0,'mark',wheel).rotation.x=PI/2;
    } else {
        const score=id.includes('scoring');
        profile(b,[[0,0],[4,0],[6,6],[6,105],[3,121],[0,121]],score ? '#226586':'#b8383b','grip');
        for (let i=0;i<9;i++) profile(b,[[6,75+i*3],[6.2,75+i*3],[6.2,76+i*3],[6,76+i*3]],'rubber','rib');
        if (score) {
            profile(b,[[3,119],[0.8,142]],'chrome','stylus');
            b.add(new THREE.SphereGeometry(1.4,16,10),mat('chrome'),142,0,0,'ball');
        } else b.add(tube([[120,0,0],[136,0,0],[141,3,0],[139,7,0],[134,8,0]],0.95),mat('chrome'),0,0,0,'hook');
    }
    return b.group;
}
