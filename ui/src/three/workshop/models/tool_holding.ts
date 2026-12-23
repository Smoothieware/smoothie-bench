// External
import * as THREE from 'three';

// Ours
import { Builder, MM, cached, cyl, extrude, helix, lathe, mat, rbox } from './kit';
import { legend } from './legend';
import type { Dims, ModelSource } from './types';

const PI = Math.PI;
type Point = [number,number];

/** Collet working dimensions in mm. Each series has a different nose and usable clamping range. */
function series(source: ModelSource): number {
    return Number(source.name.match(/ER(\d+)/i)?.[1] ?? 16);
}

/** A cut sector has walls down to the actual bore. Slots alternate which end remains joined. */
export function spring_shell(radius: number, height: number, bore: number): THREE.BufferGeometry {
    return cached('spring:'+ [radius,height,bore].join('/'), () => {
        const profile: Point[] = [[bore,0],[radius*0.68,0],[radius,0.68*height],[radius,0.72*height],
            [radius*0.79,0.73*height],[radius*0.79,0.83*height],[radius*0.96,0.84*height],
            [radius*0.88,0.98*height],[radius*0.82,height],[bore,height]];
        const positions: number[] = [];
        const indices: number[] = [];
        const count = radius<6 ? 12 : 16;
        const arc = 2*PI/count;
        const gap = 0.13/radius;
        const steps = 4;
        for (let sector=0;sector<count;sector++) {
            const start = positions.length/3;
            for (let j=0;j<=steps;j++) {
                for (const [r,y] of profile) {
                    const left = sector%2 ? y<height*0.1 : y>height*0.96;
                    const right = sector%2 ? y>height*0.96 : y<height*0.1;
                    const a = sector*arc+(left ? 0 : gap)*(1-j/steps)+(arc-(right ? 0 : gap))*j/steps;
                    positions.push(r*Math.sin(a),y,r*Math.cos(a));
                }
            }
            const n = profile.length;
            for (let j=0;j<steps;j++) {
                for (let i=0;i<n;i++) {
                    const a=start+j*n+i, b=start+j*n+(i+1)%n;
                    indices.push(a,a+n,b, b,a+n,b+n);
                }
            }
            // Triangulate the two exposed cut faces using the same profile.
            for (const tri of THREE.ShapeUtils.triangulateShape(profile.map(([r,y])=>new THREE.Vector2(r,y)),[])) {
                const [a,b,c]=tri as [number,number,number];
                const end=start+steps*n;
                indices.push(start+a,start+b,start+c,end+c,end+b,end+a);
            }
        }
        const g = new THREE.BufferGeometry();
        g.setAttribute('position',new THREE.Float32BufferAttribute(positions,3));
        g.setIndex(indices);
        const flat = g.toNonIndexed();
        flat.computeVertexNormals();
        return flat;
    });
}

/** Fit one spring collet around the shank diameter specified in the catalogue. */
export function collet(source: ModelSource, {w,h}: Dims): THREE.Group {
    const b = new Builder();
    b.group.scale.setScalar(MM);
    const diameter = Number(source.name.match(/([0-9.]+) mm/)?.[1] ?? 3);
    b.add(spring_shell(w/MM/2,h/MM,diameter/2),mat('steel'),0,0,0,'spring');
    return b.group;
}

/** Two stagger-free rows with a separate labelled seat for each bore. */
export function collet_set(source: ModelSource, {w,d,h}: Dims): THREE.Group {
    const b = new Builder();
    b.group.scale.setScalar(MM);
    const er=series(source);
    const rack=source.id.includes('rack');
    const cols=rack || er>11 ? 5 : 4;
    const rows=rack ? 1 : 2;
    const radius=er<=11 ? (er+0.5)/2 : (er+1)/2;
    const max = er===8 ? 5 : er===11 ? 7 : er===16 ? 10 : er===20 ? 13 : er===25 ? 16 : 20;
    const height=h/MM-6;
    const block=height*0.52;
    const width=w/MM;
    const depth=d/MM;
    b.add(rbox(width,block,depth,2),mat(rack ? 'wood' : '#2c465c'),0,block/2,0,'rack');
    for (let row=0;row<rows;row++) {
        for (let col=0;col<cols;col++) {
            const x=(col-(cols-1)/2)*(width-10)/cols;
            const z=(row-(rows-1)/2)*(depth-8)/rows-3;
            const bore = Math.round(max*(row*cols+col+1)/(rows*cols)*2)/2;
            b.add(cyl(radius+1,radius+1,0.8,28),mat('rubber'),x,block,z,'socket');
            const part=b.pivot('collet_'+row+'_'+col,x,5,z,{kind:'slide',axis:'y',travel:block-4});
            b.add(spring_shell(radius,height,bore/2),mat('steel'),0,0,0,'spring',part);
            const mark=b.add(legend(String(bore)),mat(rack ? 'black_oxide' : 'paper'),x,block+0.08,z+radius+2.7,'size');
            mark.scale.setScalar(0.65);
        }
    }
    return b.group;
}

/** Six flats around a round, threaded opening with a tapered extraction lip. */
function nut(b: Builder, head: THREE.Group, radius: number, height: number): void {
    const r=radius;
    const h=height;
    const shell=lathe([[0.72*r,0],[0.84*r,0],[r,0.12*h],[r,0.79*h],[0.85*r,0.96*h],
        [0.72*r,0.96*h],[0.72*r,0]],6);
    b.add(shell.toNonIndexed(),mat('black_oxide'),0,0,0,'flats',head).geometry.computeVertexNormals();
    b.add(lathe([[r*0.6,0],[r*0.74,0],[r*0.74,h*0.94],[r*0.7,h],[r*0.44,h],
        [r*0.44,h*0.92],[r*0.59,h*0.75],[r*0.6,0]]),mat('steel'),0,0,0,'lip',head);
    b.add(helix(r*0.6,0.33,h*0.68,Math.floor(h*0.5)),mat('chrome'),0,0.5,0,'thread',head);
}

/** Use the same hardware for loose and installed nuts. */
export function collet_nut(source: ModelSource, dims: Dims): THREE.Group {
    if (source.id.includes('rack')) return collet_set(source,dims);
    const b = new Builder();
    b.group.scale.setScalar(MM);
    if (source.id.includes('wrench')) {
        for (const sign of [-1,1]) {
            const jaw = sign>0 ? 11 : 9;
            const z=sign*20;
            const profile: Point[] = [[-82,-jaw],[-72,-17],[-56,-17],[-43,-7],[66,-7],[76,-10],
                [82,-5],[82,5],[76,10],[66,7],[-43,7],[-56,17],[-72,17],[-82,jaw],[-62,jaw],[-57,0],[-62,-jaw]];
            b.add(extrude(profile,5,0.5),mat('steel'),0,0,z,'spanner').rotation.x=-PI/2;
            b.add(rbox(86,5.4,8,1),mat('black_oxide'),12,0,z,'recess');
            b.add(legend(String(jaw*2)),mat('paper'),12,2.8,z,'size');
        }
        return b.group;
    }
    nut(b,b.group,dims.w/MM/2,dims.h/MM);
    const mark=b.add(legend('ER'+series(source)),mat('paper'),-dims.w/MM*0.217,dims.h/MM*0.45,dims.w/MM*0.376,'series');
    mark.rotation.order='YXZ';
    mark.rotation.set(PI/2,-PI/6,0);
    mark.scale.setScalar(dims.w/MM*0.026);
    return b.group;
}

/** Automatic changer holder with the narrow retention end down and an adjustable nose. */
export function tool_holder(source: ModelSource, {w,h}: Dims): THREE.Group {
    const b=new Builder();
    b.group.scale.setScalar(MM);
    if (source.id.includes('stand')) {
        b.add(rbox(90,10,90,4),mat('black_oxide'),0,5,0,'plate');
        for (const x of [-35,35]) for (const z of [-35,35]) b.add(cyl(4,4,3,6),mat('steel'),x,11,z,'bolt');
        b.add(lathe([[15,0],[30,0],[30,6],[24,12],[24,50],[30,54],[30,60],[19,60],[15,0]]),
            mat('#235588',0.37,0.4),0,10,0,'socket');
        return b.group;
    }
    const stud=source.id.includes('pull_stud');
    const r=stud ? 9 : w/MM*0.16;
    b.add(lathe([[0,0],[r*0.8,0],[r,2],[r,5],[r*0.55,7],[r*0.55,12],[r,14],[r,17],[0,17]]),
        mat('black_oxide'),0,0,0,'retention_knob');
    if (stud) {
        b.add(cyl(5.5,5.5,26,32),mat('steel'),0,30,0,'shank');
        b.add(helix(5.7,0.42,24,14),mat('chrome'),0,18,0,'thread');
        return b.group;
    }
    const bt=source.id.includes('bt30');
    const R=w/MM/2;
    const size=holder_series(source);
    const taper= size===30 ? 15.875 : size===20 ? 10.5 : 8;
    const length= size===30 ? 44 : size===20 ? 30 : 20;
    const flange=bt ? 16 : 10;
    const y=17+length;
    b.add(lathe([[0,0],[taper-length*7/48,0],[taper,length],[0,length]]),mat('steel'),0,17,0,'taper');
    b.add(lathe([[0,0],[R-1,0],[R,1],[R,flange*0.35],[R*0.84,flange*0.5],[R,flange*0.65],
        [R,flange-1],[R-1,flange],[0,flange]]),mat('black_oxide'),0,y,0,'gripper_flange');
    if (bt) for (const side of [-1,1]) {
        b.add(rbox(13,flange,5,0.6),mat('steel'),0,y+flange/2,side*(R-2.6),'drive_key');
    }
    const height=h/MM;
    const cap=size===30 ? 19 : size===20 ? 13 : 10;
    const neck=height-cap-y-flange;
    b.add(lathe([[0,0],[R*0.78,0],[R*0.64,neck*0.24],[R*0.56,neck],[R*0.36,neck],[R*0.36,0]]),
        mat('steel'),0,y+flange,0,'neck');
    b.add(cyl(R*0.42,R*0.42,7,32),mat('black_oxide'),0,height-cap+3,0,'register');
    const nose=b.pivot('collet_nut',0,height-cap,0,{kind:'spin',axis:'y',per_click_rad:PI/5,
        drives:[{node:'collet_nut',axis:'y',per_rad:1.5/(2*PI),min:0,max:5}]});
    nut(b,nose,R*0.76,cap);
    return b.group;
}

/** The catalogue gives the taper series in the holder name. */
function holder_series(source: ModelSource): number {
    return Number(source.name.match(/\d+/)?.[0] ?? 30);
}
