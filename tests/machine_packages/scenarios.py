"""Enumerate required runtime comparisons independently of test output."""
import hashlib
import json
from pathlib import Path
from discovery import digest, reconcile


PERIPHERALS = {
    'spindle': 'spin_stop', 'heater': 'heat_cool', 'extruder': 'extrude_retract',
    'laser': 'beam_power', 'relay': 'switch', 'fan': 'vary_speed',
    'tool_changer': 'transfer_recovery', 'gripper': 'pick_release',
    'feeder': 'feed_empty', 'servo': 'actuate_alarm',
}
PROCESSES = {
    'milling': ('face', 'pocket', 'inactive_traverse', 'limits_recovery'),
    'extrusion': ('two_layers', 'retraction', 'travel', 'cooling'),
    'laser': ('power_ramp', 'corner', 'focus', 'beam_off_travel'),
    'plotting': ('closed_contour', 'pen_lift'),
    'pick_and_place': ('transfer', 'empty_feeder', 'missed_pick'),
    'probing': ('contact', 'grazing', 'miss', 'repeatability'),
}
INPUTS = {'endstop', 'probe', 'static', 'door_closed', 'servo_alarm', 'motor_switch', 'slot_occupied'}
CHANGER = ('empty_slot', 'wrong_tool', 'interrupted', 'misalignment', 'spinning', 'failed_release',
           'double_ownership', 'restart')


def scenarios(model):
    yield 'board', 'boot', 'controller'
    yield 'workshop', 'place_run_reopen', 'machine'
    yield 'machine_view', 'motion_and_picking', 'machine'
    for field, identifier, checks in (
            ('axes', 'axis_id', ('home', 'middle', 'minimum', 'maximum')),
            ('actuators', 'actuator_id', ('direction',)),
            ('endstops', 'endstop_id', ('trigger_release',)),
            ('tools', 'mount_id', ('mount_offset',)),
            ('workholding', 'workholding_id', ('fixture_contact',)),
            ('cameras', 'camera_id', ('camera_pose', 'camera_after_motion')),
            ('probes', 'probe_id', PROCESSES['probing'])):
        for index, item in enumerate(model.get(field, [])):
            for check in checks:
                yield 'camera' if field == 'cameras' else 'simulator', check, f"{field}/{item.get(identifier, index)}"
    for joint in model.get('tree', {}).get('joints', []):
        yield 'simulator', 'joint_frames', 'joint/' + joint['joint_id']
    for item in model.get('inputs', []):
        kind = item['kind']
        key = next(iter(kind)) if isinstance(kind, dict) else kind
        if key not in INPUTS:
            raise ValueError(f'no input scenario: {key}')
        yield 'board', key + '_polarity_debounce', 'input/' + item['input_id']
    for item in model.get('peripherals', []):
        kind = item['type']
        if kind not in PERIPHERALS:
            raise ValueError(f'no peripheral scenario: {kind}')
        subject = 'peripheral/' + item['peripheral_id']
        yield 'simulator', PERIPHERALS[kind], subject
        if kind == 'tool_changer':
            for check in CHANGER:
                yield 'simulator', check, subject
    processes = model.get('processes', [])
    for index, process in enumerate(processes):
        kind = process['process']
        if kind not in PROCESSES:
            raise ValueError(f'no process scenario: {kind}')
        for check in PROCESSES[kind]:
            yield 'simulator', check, f'process/{index}/{kind}'
    if len({item['process'] for item in processes} - {'probing'}) > 1:
        yield 'simulator', 'combined_processes', 'machine'


def cases(snapshot, machine, mode):
    if mode not in ('exact', 'fast', 'both'):
        raise ValueError('unknown execution mode')
    installed = snapshot['installed']
    global_inputs = {k: v for k, v in snapshot.items() if k not in ('templates', 'installed')}
    global_inputs['installation'] = {k: v for k, v in installed.items() if k != 'machines'}
    fingerprint = hashlib.sha256(json.dumps(global_inputs, sort_keys=True).encode())
    found = False
    for group, records in [('templates', snapshot['templates']), ('installed', installed['machines'])]:
        for record in records:
            key = record['id']
            if machine is not None and key != machine:
                continue
            found = True
            context = fingerprint.copy()
            context.update(json.dumps(record, sort_keys=True).encode())
            checks = list(scenarios(record['parsed']))
            checks.extend(('shop', 'thumbnail_delivery', product) for product in record.get('products', []))
            if group == 'installed':
                checks.extend(('workshop', 'restore_placement', str(p['workshop']) + '/' + str(p['item']))
                              for p in installed['placements'] if p['machine'] == key)
            reconcile(checks, set(checks))
            for execution in (('exact', 'fast') if mode == 'both' else (mode,)):
                for consumer, scenario, subject in checks:
                    yield dict(group=group, machine=key, source=record['source'], inputs=context.hexdigest(),
                               mode=execution, consumer=consumer, scenario=scenario, subject=subject)
    if not found:
        raise ValueError('empty selection')


def compare_results(required, results):
    def key(row):
        return tuple(row[k] for k in ('group', 'machine', 'source', 'inputs', 'mode', 'consumer',
                                      'scenario', 'subject'))
    if not required:
        raise ValueError('empty matrix')
    reconcile([key(row) for row in required], [key(row) for row in results])
    for row in results:
        if (row.get('verdict') != 'pass' or not row.get('command') or not row.get('reason')
                or row.get('expected') is None or row['expected'] != row.get('actual')
                or not row.get('path') or digest(Path(row['path'])) != row.get('evidence_sha256')):
            raise ValueError(f'incomplete or mismatched evidence: {key(row)}')
    return len(required)
