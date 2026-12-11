"""Compatibility contract for Smoothie V2's kernel and the POSIX port.

The port is from FreeRTOS-Kernel commit 9c048e0c71ee43630394981a86f5265bc57131e4;
its MIT copyright and permission notices remain in the staged source files.
"""
import hashlib

PORT_HASHES = {
    'port.c': '8de47ed3c654e2a87e189a389e22cb763d0eb6de880a48a50928823eca56de60',
    'portmacro.h': 'a7013de63af5cfe2aea4864a7b9b734e91e7f0390c36803a1a3020a8a75d22fe',
    'utils/wait_for_event.c': '1ddfc0eb3b6428a2e247f97427ecf0685be8d2a88c55d9cf02f59f8b2d38bcbb',
    'utils/wait_for_event.h': 'b60bc7226d152b654e5aa3644c99cb46943288ff268e12d84a9d7f1fe147815a',
}
FIRMWARE_HASHES = {
    'src/tasks.c': '32afae852259b7c0dd9fd781154284a5aa6ab415f7dcfdb1f704d5d206da49e7',
    'include/portable.h': 'f2ad0a0eeaaa5903c25bbf83c668df0f0f18f36e194b87da9c79b1be4c043f6f',
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def replace_once(path, old, new):
    text = path.read_text()
    if text.count(old) != 1:
        raise ValueError(f'incompatible patch: {path}')
    path.write_text(text.replace(old, new))


def adapt(root):
    replace_once(root / 'kernel/include/portable.h',
        'pxPortInitialiseStack( StackType_t *pxTopOfStack, TaskFunction_t pxCode, void *pvParameters )',
        'pxPortInitialiseStack( StackType_t *pxTopOfStack, StackType_t *pxEndOfStack, TaskFunction_t pxCode, void *pvParameters )')
    replace_once(root / 'kernel/src/tasks.c',
        'pxPortInitialiseStack( pxTopOfStack, pxTaskCode, pvParameters );',
        'pxPortInitialiseStack( pxTopOfStack, pxNewTCB->pxStack, pxTaskCode, pvParameters );')
    replace_once(root / 'port/port.c', '*&xSchedulerOriginalSignalMask );', '&xSchedulerOriginalSignalMask );')
