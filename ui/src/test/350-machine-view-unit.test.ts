// External
import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';

// Ours
import { MachineDetail } from '../three/workshop/machine_detail';
import { make_snapshot } from './fixtures';
import { closest, local_point, MachineNavigation, restored } from '../three/workshop/machine_navigation';
import { bind_tip } from '../three/workshop/tool_tracking';
import { ViewShift } from '../three/panel_pick';
import { blend } from '../three/workshop/camera_levels';
import { MachineStage } from '../three/workshop/machine_stage';
import { machine_pose, vertices_of } from '../three/workshop/machine_view';
import { RoomCamera } from '../three/workshop/room_camera';
import { STAGE_LAYER } from '../three/workshop/stage_focus';

/** A small asymmetric machine with a tall, thin post near one end. */
function fixture(): THREE.Group {
    const group = new THREE.Group();
    group.position.set(6, 1, -0.5);
    const post = new THREE.Mesh(new THREE.BoxGeometry(0.01, 1.3, 0.01));
    post.position.set(0.45, 0.65, 0.34);
    return group.add(new THREE.Mesh(new THREE.BoxGeometry(1, 0.1, 0.7)), post);
}

describe('machine close-up', () => {
    it.each([[1280, 720, 0], [1280, 720, 480], [720, 1080, 0], [720, 1080, 320], [1440, 900, 480], [1200, 800, 0], [1200, 800, 620], [720, 960, 310]])(
        'should centre an asymmetric machine in the uncovered pixels of a %i by %i canvas with a %i dock',
        (width, height, dock) => {
            const camera = new THREE.PerspectiveCamera(40, width / height, 0.01, 100);
            const shift = new ViewShift(() => camera);
            shift.apply(width, height);
            shift.set(dock);
            const points = vertices_of(fixture());
            for (const yaw of [0, -0.3, 2.85, Math.PI]) {
                const { eye, target } = machine_pose(points, camera.fov, shift.free_aspect, yaw);
                camera.position.set(eye.x, eye.y, eye.z);
                camera.lookAt(target.x, target.y, target.z);
                camera.updateMatrixWorld();
                const pixels = points.map(point => point.clone().project(camera));
                expect(pixels.every(point => point.z > -1 && point.z < 1)).toBe(true);
                const x = pixels.map(p => (p.x + 1) * width / 2);
                const y = pixels.map(p => (1 - p.y) * height / 2);
                expect(Math.min(...x) + Math.max(...x)).toBeCloseTo(width - dock, 3);
                expect(Math.min(...y) + Math.max(...y)).toBeCloseTo(height, 3);
                expect(Math.min(...x)).toBeGreaterThan(0);
                expect(Math.max(...x)).toBeLessThan(width - dock);
                expect(Math.min(...y)).toBeGreaterThan(0);
                expect(Math.max(...y)).toBeLessThan(height);
            }
        },
    );

    it('should face the rotated machine independently of a tray item travelling from a distant bench', () => {
        const stage = new MachineStage();
        const host = fixture(), tray = fixture();
        host.rotation.y = Math.PI / 2;
        tray.userData.tray_for = 'host';
        tray.position.x = -20;
        const groups = new Map([['host', host], ['wheel', tray]]);
        stage.prepare('host', groups, {}, id => id === 'host');
        const pose = stage.pose(40, 1.5);
        expect(pose.eye.x).toBeGreaterThan(pose.target.x);
        expect(pose.eye.z).toBeCloseTo(pose.target.z);
        expect(stage.targets).toContain(tray);
        tray.position.x = 6;
        stage.prepare('host', groups, {}, id => id === 'host');
        expect(stage.pose(40, 1.5)).toEqual(pose);
        stage.restore();
        expect(stage.targets).toHaveLength(0);
    });

    it('should restore reused models after a failed draw, a direct switch and repeated exits', () => {
        const stage = new MachineStage();
        const host = fixture(), neighbour = fixture();
        const shared = new THREE.MeshStandardMaterial();
        const glass = new THREE.MeshStandardMaterial({ transparent: true, opacity: 0.35 });
        const finishes = [shared, glass];
        const panel = new THREE.Mesh(new THREE.BoxGeometry(), finishes);
        const body = new THREE.Mesh(new THREE.BoxGeometry(), shared);
        // Six box faces alternate between the two supplied finishes.
        panel.geometry.groups.forEach((face, index) => { face.materialIndex = index % finishes.length; });
        panel.castShadow = true;
        body.layers.enable(5);
        const mask = body.layers.mask;
        host.add(body);
        neighbour.add(panel, new THREE.Sprite());
        const groups = new Map([['host', host], ['other', neighbour]]);
        for (let visit = 0; visit < 20; visit++) {
            panel.material = finishes;
            stage.prepare('host', groups, {}, () => true);
            expect(stage.targets).not.toContain(neighbour);
            const camera = new THREE.PerspectiveCamera(40, 1, 0.001, 40);
            const pose = { eye: { x: 6, y: 1, z: 2 }, target: { x: 6, y: 1, z: -0.5 } };
            stage.obstructions.update(pose, camera, stage.diagonal, 0);
            expect(() => stage.draw(() => {
                expect(body.layers.mask).toBe(mask | (1 << STAGE_LAYER));
                expect(panel.material[0]).not.toBe(shared);
                expect(panel.material[0]?.transparent).toBe(true);
                expect(panel.castShadow).toBe(false);
                expect(shared.transparent).toBe(false);
                throw new Error('interrupted draw');
            })).toThrow('interrupted draw');
            expect(panel.material).toBe(finishes);
            expect(glass.opacity).toBe(0.35);
            expect(panel.castShadow).toBe(true);
            expect(body.layers.mask).toBe(mask);
            const replacement = [glass, shared];
            panel.material = replacement;
            stage.draw(() => expect(panel.material).not.toBe(replacement));
            expect(panel.material).toBe(replacement);
            stage.prepare('other', groups, {}, () => true);
            stage.obstructions.update(pose, camera, stage.diagonal, 1);
            stage.draw(() => {
                expect(body.material.transparent).toBe(true);
                expect(panel.material).toBe(replacement);
            });
            stage.restore();
            stage.restore();
            expect(body.material).toBe(shared);
            expect(body.layers.mask).toBe(mask);
            expect(stage.ghost_count).toBe(0);
            expect(stage.targets.length).toBe(0);
            expect(glass.depthWrite).toBe(true);
        }
    });

    it('should drop a previous visit’s pan and zoom while keeping the bench framing', () => {
        let key = 'bench';
        const eye = new RoomCamera(() => key);
        eye.is_reduced_motion = true;
        const pose = machine_pose(vertices_of(fixture()), 40, 1.5);
        eye.go(pose);
        eye.zoom_step(-1, 0.1, 1);
        eye.pan(40, -30, 800);
        const bench = eye.camera.position.clone();
        key = 'machine';
        eye.begin_close_up();
        eye.go(pose);
        eye.zoom_step(-1, 0.1, 1);
        eye.pan(-120, 45, 800);
        key = 'bench';
        eye.go(pose);
        expect(eye.camera.position.equals(bench)).toBe(true);
        key = 'machine';
        eye.begin_close_up();
        eye.go(pose);
        expect(eye.zoom()).toBe(1);
        expect(eye.camera.position.distanceTo(new THREE.Vector3(pose.eye.x, pose.eye.y, pose.eye.z))).toBeLessThan(1e-8);
    });

    it('orbits an off-centre object without losing the zoomed radius or applying pan twice', () => {
        const eye = new RoomCamera(() => 'room');
        eye.jump({ eye: { x: 0, y: 1, z: 4 }, target: { x: 0, y: 0, z: 0 } });
        eye.zoom_step(-1, 0.1, 1);
        eye.pan(40, -30, 800);
        const centre = new THREE.Vector3(1, 0.5, 0);
        const before = eye.camera.position.clone();
        eye.orbit_around(centre, { x: 100, y: 12 });
        expect(eye.displayed().target).toMatchObject({ x: centre.x, y: centre.y, z: centre.z });
        expect(eye.camera.position.distanceTo(centre)).toBeCloseTo(before.distanceTo(centre));
        expect(eye.camera.position.distanceTo(before)).toBeGreaterThan(1);
    });

    it('should glide around the subject when leaving from behind', () => {
        const target = { x: 5, y: 1, z: 0 };
        const mid = blend({ target, eye: { ...target, z: -2 } }, { target, eye: { ...target, z: 2 } }, 0.5);
        expect(Math.hypot(mid.eye.x - 5, mid.eye.z)).toBeCloseTo(2);
    });
});

/** One deterministic visit with the actual projection and an asymmetric fixture. */
function visit(storage?: import('../three/workshop/machine_navigation').ViewStorage) {
    const stage = new MachineStage();
    const host = fixture();
    const eye = new RoomCamera(() => 'host');
    const subject = { workshop: 'test', item: 'host', definition: 'mill', bench: 'one' };
    eye.camera.aspect = 1.6;
    eye.camera.updateProjectionMatrix();
    eye.jump({ eye: { x: 6, y: 2, z: 2 }, target: { x: 6, y: 1, z: 0 } });
    let time = 0;
    const nav = new MachineNavigation({ eye, stage, storage, now: () => time, wake: () => {} });
    const prepare = (): void => stage.prepare('host', new Map([['host', host]]), {}, () => true);
    prepare();
    nav.enter(subject);
    nav.layout(1280, 800, true);
    return { stage, host, eye, nav, prepare, subject, advance: (ms: number) => { time = ms; nav.step(); } };
}

describe('machine navigation ownership', () => {
    it.each([0, 32, 160, 304])('should interrupt the displayed eye at %i ms without a stale finish', ms => {
        const { nav, eye, advance } = visit();
        advance(ms);
        const before = eye.camera.position.clone();
        nav.drag(0, 0);
        expect(eye.camera.position.distanceTo(before)).toBeLessThan(1e-9);
        nav.drag(20, 10);
        const manual = eye.camera.position.clone();
        advance(900);
        expect(eye.camera.position.equals(manual)).toBe(true);
    });

    it('should keep a marked point under the cursor through twenty wheel steps and reach a two millimetre field', () => {
        const { nav, eye, advance } = visit();
        advance(320);
        const ray = new THREE.Raycaster();
        const cursor = new THREE.Vector2(0.17, -0.12);
        ray.setFromCamera(cursor, eye.camera);
        const mark = ray.ray.at(1.7, new THREE.Vector3());
        for (const sign of [-1, 1]) for (let i = 0; i < 10; i++) {
            ray.setFromCamera(cursor, eye.camera);
            nav.wheel(sign * 60, 0, ray.ray, mark);
            const screen = mark.clone().project(eye.camera);
            expect(Math.hypot((screen.x - cursor.x) * 640, (screen.y - cursor.y) * 400)).toBeLessThan(1e-8);
        }
        expect(closest(40)).toBeCloseTo(0.00274748, 7);
        expect(closest(40) / 2).toBeCloseTo(0.001374, 6);
        for (let i = 0; i < 30; i++) {
            ray.setFromCamera(new THREE.Vector2(), eye.camera);
            nav.wheel(-1, 2, ray.ray);
        }
        expect(eye.camera.near).toBeCloseTo(closest(40) / 100, 8);
        const target = new THREE.Vector3().copy(eye.displayed().target);
        const edge = new THREE.Vector3(0, 0.0005, 0).applyQuaternion(eye.camera.quaternion).add(target);
        expect(edge.project(eye.camera).y).toBeCloseTo(0.5, 6);
        nav.leave();
    });

    it('should retain a local pivot on a moved, rotated host and clear it on Home', () => {
        const { nav, eye, stage, subject, host, prepare, advance } = visit();
        advance(400);
        nav.drag(Math.PI / 0.008, 0);
        nav.pan(12, 4);
        const pivot = local_point(stage.root, new THREE.Vector3().copy(eye.displayed().target))!;
        nav.leave();
        host.position.x -= 4;
        host.rotation.y = Math.PI / 2;
        prepare();
        nav.enter(subject);
        nav.layout(1280, 800, true);
        advance(800);
        const aim = new THREE.Vector3().copy(eye.displayed().target);
        expect(local_point(stage.root, aim)!.distanceTo(pivot)).toBeLessThan(0.0001);
        expect(eye.camera.position.x).toBeLessThan(aim.x);
        nav.home();
        nav.leave();
        nav.enter(subject);
        nav.layout(1280, 800, true);
        advance(1200);
        expect(eye.camera.position.x).toBeGreaterThan(eye.displayed().target.x);
    });

    it('should reject incompatible signatures, incomplete points and singular transforms', () => {
        const { stage, subject } = visit();
        const row = { ...subject, schema: 1 as const, yaw: 7, pitch: 4, ratio: 1, pivot_kind: 'explicit' as const, pivot: [0, 0, 0] as [number, number, number], diagonal: stage.diagonal };
        expect(restored(row, subject, stage)?.pitch).toBeCloseTo(85 * Math.PI / 180);
        for (const bad of [{ definition: 'other' }, { ratio: NaN }, { diagonal: 0 }, { diagonal: stage.diagonal * 2 }, { pivot: [8, 8, 8] }, { pivot: [0] }]) {
            expect(restored({ ...row, ...bad } as typeof row, subject, stage)).toBeNull();
        }
        expect(local_point(new THREE.Matrix4().makeScale(0, 1, 1), new THREE.Vector3())).toBeNull();
        for (const scale of [0.001, 0.002]) {
            const matrix = new THREE.Matrix4().makeRotationY(Math.PI / 2).scale(new THREE.Vector3().setScalar(scale)).setPosition(5, 6, 7);
            const point = new THREE.Vector3(20, 30, -40);
            expect(local_point(matrix, point.clone().applyMatrix4(matrix))!.distanceTo(point)).toBeLessThan(1e-6);
        }
    });

    it('should apply the moving bed once and follow the interpolated link through rotation', () => {
        const link = new THREE.Matrix4().makeTranslation(20, 0, 0);
        for (const angle of [0, Math.PI / 2]) {
            const bed = new THREE.Matrix4().makeRotationZ(angle).setPosition(15, 0, 0);
            const part = new THREE.Vector3(20, 0, 0).applyMatrix4(bed.clone().invert());
            const local = bind_tip(part, bed, link)!;
            expect(local.length()).toBeLessThan(1e-8);
            expect(local.clone().applyMatrix4(link).x).toBeCloseTo(20);
            expect(local.clone().applyMatrix4(new THREE.Matrix4().makeTranslation(10, 0, 0)).x).toBeCloseTo(10);
        }
    });

    it('should keep unrelated neighbours opaque, delay edge clearing and release every draw mutation', () => {
        const { stage, eye, advance } = visit();
        advance(320);
        const wall = new THREE.Mesh(new THREE.PlaneGeometry(3, 3));
        const box = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1));
        const material = box.material;
        const pose = eye.displayed();
        for (const node of [wall, box]) node.position.copy(pose.eye).lerp(new THREE.Vector3().copy(pose.target), 0.5);
        stage.obstructions.register(wall, true);
        stage.obstructions.register(box);
        for (const ms of [0, 100, 121]) {
            stage.obstructions.update(pose, eye.camera, stage.diagonal, ms);
            stage.draw(() => {
                expect(wall.visible).toBe(ms >= 120);
                expect(box.material === material).toBe(ms >= 120);
            });
            expect(wall.visible).toBe(true);
            expect(box.material).toBe(material);
            wall.position.x = box.position.x = 100;
        }
    });

    it('should ignore a late read between switches and leave no callbacks after the fourth change', async () => {
        let resolve!: (row: import('../persistence/ui_preferences').MachineBookmark) => void;
        const { nav, stage, eye, advance, subject } = visit({
            read_machine_view: () => new Promise(done => { resolve = done; }),
            save_machine_view: async () => {},
        });
        const late = resolve;
        advance(60);
        nav.leave();
        nav.enter({ ...subject, item: 'B', bench: 'two' }, 'one');
        nav.layout(1280, 800, true);
        late({ ...subject, schema: 1, diagonal: stage.diagonal, yaw: 2, pitch: 0.3, ratio: 0.12, pivot_kind: 'explicit', pivot: [0, 0, 0] });
        await Promise.resolve();
        advance(120);
        nav.leave();
        nav.enter(subject, 'two');
        nav.layout(1280, 800, true);
        expect(eye.zoom()).toBe(1);
        advance(180);
        nav.leave();
        stage.restore();
        const final = eye.camera.position.clone();
        advance(1000);
        expect(nav.serial).toBe(6);
        expect(eye.camera.position.equals(final)).toBe(true);
        expect(stage.targets.length + stage.ghost_count).toBe(0);
    });

    it('should ignore measurement geometry and keep repeated Home and dock sizes still', () => {
        const { nav, host, prepare, advance, eye } = visit();
        advance(320);
        const initial = eye.camera.position.clone();
        const overlay = new THREE.Group();
        overlay.userData.measurement = true;
        host.add(overlay.add(new THREE.Mesh(new THREE.BoxGeometry(15, 2, 1))));
        prepare();
        nav.layout(1280, 800, true);
        nav.home();
        const serial = nav.serial;
        nav.home();
        nav.layout(1280, 800, true);
        expect(nav.serial).toBe(serial);
        expect(eye.camera.position.distanceTo(initial)).toBeLessThan(1e-10);
    });

    it('should rebase rear pan at the displayed scale and honour reduced motion', () => {
        const { nav, eye, advance } = visit();
        eye.is_reduced_motion = true;
        advance(1);
        nav.drag(Math.PI / 0.008, 0);
        const target = new THREE.Vector3().copy(eye.displayed().target);
        const pixel = target.distanceTo(eye.camera.position) * 2 * Math.tan(Math.PI / 9) / 800;
        nav.pan(10, 10);
        const change = new THREE.Vector3().copy(eye.displayed().target).sub(target).applyQuaternion(eye.camera.quaternion.clone().invert());
        expect(change.x).toBeCloseTo(-10 * pixel, 9);
        expect(change.y).toBeCloseTo(10 * pixel, 9);
        nav.home();
        expect(nav.step()).toBe(false);
    });

    it('should follow an empty rack spindle through pickup and return until disconnected', () => {
        const { nav, eye, advance } = visit();
        advance(320);
        const tip = vi.fn(() => new THREE.Vector3().copy(eye.displayed().target));
        const models = { tip_binding: () => tip };
        const frame = make_snapshot();
        const tool = frame.machine!.tool;
        tool.active_tool = null;
        tool.assemblies = [{ assembly_id: 'a', workshop_item_id: null, tool_id: 'flat', slot_id: 'p3', changer_id: 'rack', spindle_id: 'main', owner: 'pocket' }];
        nav.tracking.accept(models, 'host', 'one', frame);
        nav.toggle_follow();
        for (const loaded of [true, false]) {
            tip.mockClear();
            advance(loaded ? 2400 : 4600);
            expect(nav.following).toBe(true);
            expect(nav.follow_problem).toBeNull();
            expect(tip).not.toHaveBeenCalled();
            tool.active_tool = loaded ? 'flat' : null;
            tool.loaded_slot = loaded ? 3 : null;
            tool.assemblies[0]!.owner = loaded ? 'spindle' : 'pocket';
            nav.tracking.accept(models, 'host', 'one', frame);
            advance(loaded ? 2500 : 4700);
            expect(tip).toHaveBeenCalled();
            expect(nav.following).toBe(true);
        }
        nav.tracking.reconcile(new Map());
        advance(4800);
        expect(nav.following).toBe(false);
        tool.assemblies.push({ ...tool.assemblies[0]!, assembly_id: 'b', spindle_id: 'second' });
        nav.tracking.accept(models, 'host', 'one', frame);
        expect(nav.follow_problem).toContain('No active tool');
    });

    it('should freeze paused samples, detach on a new generation and expire silence after two seconds', () => {
        const { nav, eye, advance } = visit();
        advance(320);
        const point = new THREE.Vector3().copy(eye.displayed().target);
        const models = { tip_binding: () => () => point.clone() };
        const frame = make_snapshot();
        nav.tracking.accept(models, 'host', 'one', frame);
        nav.toggle_follow();
        const old = eye.camera.position.clone();
        point.x += 0.2;
        nav.tracking.accept(models, 'host', 'one', make_snapshot({ is_paused: true }));
        advance(450);
        expect(nav.following).toBe(true);
        expect(eye.camera.position.equals(old)).toBe(true);
        nav.tracking.accept(models, 'host', 'one', frame);
        advance(500);
        expect(eye.camera.position.x - old.x).toBeCloseTo(0.2 * (1 - Math.exp(-0.05 / 0.09)), 8);
        nav.tracking.accept(models, 'host', 'one', { ...frame, generation: 2 });
        advance(510);
        expect(nav.following).toBe(false);
        nav.toggle_follow();
        advance(2499);
        expect(nav.following).toBe(true);
        advance(2500);
        expect(nav.following).toBe(false);
        expect(nav.follow_problem).toContain('expired');
        frame.machine!.pose_valid = false;
        nav.tracking.accept(models, 'host', 'one', frame);
        expect(nav.follow_problem).toContain('unavailable');
        frame.machine!.pose_valid = true;
        frame.machine!.tool.active_tool = null;
        nav.tracking.accept(models, 'host', 'one', frame);
        expect(nav.follow_problem).toContain('No active tool');
        nav.tracking.accept({ tip_binding: () => null }, 'host', 'one', make_snapshot());
        expect(nav.follow_problem).toContain('No matching');
    });

    it('should preserve a wheel adjustment when the final model replaces the placeholder', () => {
        const { nav, eye, host, prepare, subject, advance } = visit();
        nav.leave();
        nav.enter(subject);
        nav.layout(1280, 800, false);
        advance(320);
        nav.zoom_step(-100);
        const manual = eye.camera.position.clone();
        host.add(new THREE.Mesh(new THREE.BoxGeometry(1.3, 1, 1)));
        prepare();
        nav.layout(1280, 800, true);
        advance(640);
        expect(eye.camera.position.distanceTo(manual)).toBeLessThan(1e-10);
        nav.leave();
    });

    it('should preserve a half millimetre cutting edge at the closest distance with an offset canvas', () => {
        const { nav, eye, advance } = visit();
        advance(320);
        const centre = new THREE.Vector3().copy(eye.displayed().target);
        const cutter = new THREE.Mesh(new THREE.CylinderGeometry(0.00025, 0.00025, 0.004, 32));
        cutter.position.copy(centre);
        cutter.quaternion.copy(eye.camera.quaternion);
        nav.detail(vertices_of(cutter), centre);
        advance(520);
        for (let i = 0; i < 10; i++) nav.zoom_step(-240);
        const origin = 37;
        const x = (side: number): number => origin + 640 * (1 + new THREE.Vector3(side * 0.00025, 0, 0).applyQuaternion(eye.camera.quaternion).add(centre).project(eye.camera).x);
        expect(x(1) - x(-1)).toBeCloseTo(800 / 4, 6);
        expect((x(1) + x(-1)) / 2).toBeCloseTo(origin + 640, 6);
        nav.leave();
    });

    it('should follow a rotating stock contact only during its focus flight and unwind exactly once', () => {
        const { nav, eye, host, advance } = visit();
        advance(320);
        const initial = eye.camera.position.clone();
        const stock = new THREE.Group();
        host.add(stock);
        const detail = new MachineDetail(nav, moving => moving ? stock : host);
        const local = new THREE.Vector3(0.18, 0, 0);
        detail.select(stock, 'Stock', stock.localToWorld(local.clone()));
        detail.focus();
        advance(400);
        stock.rotation.y = Math.PI / 2;
        advance(520);
        const final = stock.localToWorld(local.clone());
        expect(final.distanceTo(new THREE.Vector3().copy(eye.displayed().target))).toBeLessThan(1e-10);
        stock.rotation.y = Math.PI;
        advance(600);
        expect(final.distanceTo(new THREE.Vector3().copy(eye.displayed().target))).toBeLessThan(1e-10);
        detail.focus();
        advance(800);
        expect(nav.back()).toBe(true);
        advance(1000);
        expect(eye.camera.position.distanceTo(initial)).toBeLessThan(1e-10);
        expect(nav.back()).toBe(false);
    });

    it('should distinguish a body double click from a different target, a drag or a switch', () => {
        const { nav, host, advance } = visit();
        advance(320);
        const detail = new MachineDetail(nav, () => host);
        const hit = { id: 'host', mesh: 'post', is_core: false, panel: null, point: host.position.clone() };
        const event = (timeStamp: number, x = 20): MouseEvent => ({ timeStamp, clientX: x, clientY: 40 } as MouseEvent);
        let resets = 0;
        const reset = (): void => { resets++; };
        detail.click(hit, event(0));
        detail.click(hit, event(351));
        detail.double(hit, event(351), reset);
        detail.click(hit, event(400));
        detail.click(hit, event(430, 26));
        detail.double(hit, event(430, 26), reset);
        detail.click(hit, event(500));
        detail.clear();
        detail.click(hit, event(510));
        detail.double(hit, event(510), reset);
        detail.click(hit, event(520));
        detail.click({ ...hit, mesh: 'power' }, event(530));
        detail.double(hit, event(530), reset);
        detail.click(hit, event(600));
        detail.click({ ...hit, id: 'other' }, event(620));
        detail.double(hit, event(620), reset);
        expect(resets).toBe(0);
        detail.click(hit, event(700));
        detail.click(hit, event(720));
        detail.double(hit, event(720), reset);
        detail.double(hit, event(720), reset);
        expect(resets).toBe(1);
    });

    it('should leave the displayed pose intact on manual detachment from follow', () => {
        const { nav, eye, advance } = visit();
        advance(320);
        const point = new THREE.Vector3().copy(eye.displayed().target);
        nav.tracking.accept({ tip_binding: () => () => point }, 'host', 'session', make_snapshot());
        nav.toggle_follow();
        point.x += 0.1;
        advance(370);
        const before = eye.camera.position.clone();
        nav.drag(0, 0);
        expect(nav.mode).toBe('free');
        advance(500);
        expect(before.distanceTo(eye.camera.position)).toBeLessThan(1e-9);
    });
});
