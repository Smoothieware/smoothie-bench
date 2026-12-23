// External
import * as THREE from 'three';

// Ours
import { Builder, MM, cyl, lathe, mat } from './kit';
import { spring_shell } from './tool_holding';
import type { ModelRule } from './types';

/** Millimetres above the cutter end or ball centre. The fork spans 44 to 48 mm. */
export function drawbar_holder(bore_mm: number): THREE.Group {
    const b = new Builder();
    b.group.name = 'drawbar_holder';
    b.group.scale.setScalar(MM);
    b.add(lathe([[10,30],[13,30],[14,32],[14,39],[13,40],[10,40],[10,30]], 6), mat('black_oxide'), 0,0,0,'collet_nut');
    b.add(spring_shell(10,12,bore_mm/2), mat('steel'), 0,28,0,'spring_collet');
    // Keep the 4 mm jaws within the straight groove at both axial limits.
    // The upper flange also clears the socket face at 51 mm.
    b.add(lathe([[0,39],[16,39],[19,41],[19,43],[14,43.8],[14,48.2],[19,49],[19,50.8],[13,50.8],
        [13,51],[9,80],[0,80]]), mat('steel'), 0,0,0,'grooved_flange_and_taper');
    b.add(lathe([[0,80],[7,80],[7,84],[4,85],[4,92],[7,94],[7,98],[6,99],[0,99]]),
        mat('black_oxide'), 0,0,0,'pull_stud');
    return b.group;
}

/** Battery housing and optical windows below the collet. Origin at the ball centre. */
function wireless_probe(): THREE.Group {
    const b = new Builder();
    b.add(new THREE.SphereGeometry(1,24,16), mat('#be103e',0.12,0.2), 0,0,0,'ruby_ball');
    b.add(cyl(0.65,0.48,12), mat('chrome'), 0,6.6,0,'stylus');
    b.add(lathe([[0,11],[2,11],[3,12],[3,14],[10,15],[15,17],[15,18],[0,18]]), mat('steel'), 0,0,0,'stylus_socket');
    b.add(cyl(16,16,6,48), mat('#16232f',0.16,0.3), 0,21,0,'receiver_band');
    for (let i = 0; i < 8; i++) {
        const angle = i*Math.PI/4;
        const window = b.add(cyl(1.7,1.7,0.8,20), mat(i%2 ? '#36c6ac' : '#82152b',0.15),
            16*Math.sin(angle),21,16*Math.cos(angle),'optical_window');
        window.rotation.set(Math.PI/2,angle,0,'YXZ');
    }
    b.add(lathe([[0,24],[16,24],[16,25],[14,27],[6,27],[6,34],[0,34]]), mat('steel'), 0,0,0,'battery_cap_and_shank');
    const assembly = drawbar_holder(12);
    assembly.add(b.group);
    return assembly;
}

/** The exposed pad matches the bed sensor's 8 mm radius and 40 mm top plane. */
function height_setter(): THREE.Group {
    const b = new Builder();
    b.group.scale.setScalar(MM);
    b.add(lathe([[0,0],[20,0],[20,5],[16,6],[16,27],[15,28],[0,28]]),mat('black_oxide'),0,0,0,'base');
    b.add(cyl(16,16,4,40),mat('#e4aa27'),0,29,0,'collar');
    b.add(lathe([[0,31],[13,31],[11,33],[12,34],[10,36],[0,36]]),mat('black_oxide'),0,0,0,'bellows');
    b.add(cyl(8,8,4,40),mat('chrome'),0,38,0,'contact_pad');
    b.add(cyl(3,3,5,6),mat('brass'),0,13,17,'cable_gland').rotation.x = Math.PI/2;
    return b.group;
}

export const PROBING_RULES: ModelRule[] = [
    { name: 'wireless_probe', match: s => s.id === 'probe_wireless', build: wireless_probe },
    { name: 'height_setter', match: s => s.id === 'tool_height_sensor', build: height_setter },
];
