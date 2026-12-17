// External
import * as THREE from 'three';

// Ours
import { cached } from './kit';

// Five rows per character. Each octal digit encodes the three columns of a row.
const FONT: Record<string, string> = {
    A:'25755', B:'65656', C:'34443', D:'65556', E:'74647', F:'74644', G:'34553',
    H:'55755', I:'72227', J:'11152', K:'55655', L:'44447', M:'57755', N:'57555',
    O:'25552', P:'65644', Q:'25573', R:'65655', S:'34216', T:'72222', U:'55557',
    V:'55552', W:'55775', X:'55255', Y:'55222', Z:'71247',
    0:'75557', 1:'26227', 2:'71247', 3:'71217', 4:'55711', 5:'74617', 6:'64757',
    7:'71122', 8:'75757', 9:'75713', '+':'02720', '-':'00700', '.':'00002',
    '/':'11244', '*':'05250', '=':'07070', ',':'00024', ';':'02024', "'":'22000',
    '[':'64446', ']':'31113', '\\':'44211', '`':'42000', ' ':'00000',
};

/** One local, upward-facing print per cap, also available to offline exporters without a canvas. */
export function legend(text: string): THREE.BufferGeometry {
    return cached('legend:' + text, () => {
        const points: number[] = [];
        for (const [i, letter] of [...text].entries()) {
            const rows = FONT[letter]!;
            for (let row = 0; row < 5; row++) {
                for (let col = 0; col < 3; col++) {
                    if (!(Number(rows[row]) & (4 >> col))) continue;
                    const x = i * 4 + col - text.length * 2 + 0.5;
                    const z = row - 2.5;
                    points.push(x,0,z, x,0,z+1, x+1,0,z, x+1,0,z, x,0,z+1, x+1,0,z+1);
                }
            }
        }
        const g = new THREE.BufferGeometry();
        g.setAttribute('position', new THREE.Float32BufferAttribute(points, 3));
        g.computeVertexNormals();
        return g;
    });
}
