import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
FIRMWARE = Path(os.environ['SMOOTHIE_V2_FIRMWARE'])
TOOL = ROOT / 'tools/stage_v2_host.py'
FILES = (
    'src/Module.h', 'src/main.cpp', 'src/CommandShell.cpp', 'src/Consoles.cpp',
    'src/libs/MemoryPool.cpp', 'src/libs/MemoryPool.h', 'src/libs/SlowTicker.cpp',
    'src/libs/OutputStream.h', 'src/libs/OutputStream.cpp', 'src/libs/MessageQueue.cpp',
    'src/modules/utils/network/Network.cpp', 'src/modules/utils/network/Shell.cpp', 'src/modules/utils/player/Player.cpp', 'src/modules/utils/player/Player.h', 'src/modules/tools/temperaturecontrol/TemperatureControl.cpp',
    'src/modules/tools/zprobe/CartGridStrategy.cpp', 'src/modules/tools/zprobe/DeltaGridStrategy.cpp',
    'src/modules/utils/network/wget/wget.cpp', 'src/libs/ymodem.cpp', 'src/libs/ecce.cpp',
    'Hal/sdmmc/fatfs/integer.h', 'Hal/src/leds.cpp',
    'Hal/network/services/FreeRTOS_HTTP_server.c', 'Hal/network/services/FreeRTOS_FTP_server.c', 'Hal/network/services/ff_stdio.h', 'Hal/network/src/web_socket.cpp', 'Hal/network/src/netstat.cpp',
)


class HostStaging(unittest.TestCase):
    def test_combines_adaptations_without_changing_inputs(self):
        before = {name: (FIRMWARE / name).read_bytes() for name in FILES}
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'overlay'
            result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                                     '--output', str(output)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((output / 'manifest.json').read_text())
            for name, original in before.items():
                self.assertEqual((FIRMWARE / name).read_bytes(), original)
                self.assertEqual(manifest['inputs'][name], hashlib.sha256(original).hexdigest())
                staged = (output / name).read_bytes()
                self.assertNotEqual(staged, original, name)
                self.assertEqual(manifest['outputs'][name], hashlib.sha256(staged).hexdigest())
            self.assertIn(b'v2_load_registered_modules', (output / 'src/main.cpp').read_bytes())
            self.assertEqual((output / 'src/libs/OutputStream.h').read_bytes().count(
                b'usb_flag= closed= uploading= stop_request= false; clear_flags();'), 2)
            self.assertNotIn(b'fopen("/sd/flashme.bin"', (output / 'src/main.cpp').read_bytes())
            self.assertIn(b'USB mass storage is unsupported', (output / 'src/main.cpp').read_bytes())
            self.assertIn(b'leds[led]->set(!leds[led]->get())', (output / 'Hal/src/leds.cpp').read_bytes())
            self.assertNotIn(b'printf(config_error_msg.c_str());', (output / 'src/main.cpp').read_bytes())
            self.assertIn(b'free sbrk memory= %zu, Total free= %zu', (output / 'src/main.cpp').read_bytes())
            self.assertIn(b'v2_sd_fopen', (output / 'src/modules/utils/player/Player.cpp').read_bytes())
            shell = (output / 'src/modules/utils/network/Shell.cpp').read_bytes()
            self.assertLess(shell.index(b'p_shell->os->retire()'), shell.index(b'FreeRTOS_closesocket(p_shell->socket)'))
            http = (output / 'Hal/network/services/FreeRTOS_HTTP_server.c').read_bytes()
            self.assertLess(http.index(b'delete_websocket_handler(pxClient);'), http.index(b'FreeRTOS_closesocket( pxClient->xSocket );'))
            self.assertIn(b'ws->os->retire()', (output / 'Hal/network/src/web_socket.cpp').read_bytes())
            ftp = (output / 'Hal/network/services/FreeRTOS_FTP_server.c').read_bytes()
            self.assertIn(b'sscanf( pcPtr, "%u", &pxClient->ulRestartOffset )', ftp)
            self.assertIn(b'#define ff_fopen v2_sd_fopen', (output / 'Hal/network/services/ff_stdio.h').read_bytes())
            self.assertIn(b'#define ff_remove(a) v2_sd_unlink(a)', (output / 'Hal/network/services/ff_stdio.h').read_bytes())
            self.assertIn(b'v2_sd_fopen(state.line, "wb")', (output / 'Hal/network/src/web_socket.cpp').read_bytes())
            for name in ('src/modules/tools/zprobe/CartGridStrategy.cpp', 'src/modules/tools/zprobe/DeltaGridStrategy.cpp',
                         'src/modules/utils/network/wget/wget.cpp', 'src/libs/ymodem.cpp'):
                self.assertIn(b'v2_sd_fopen(', (output / name).read_bytes())
            self.assertIn(b'V2SdFileStream inFile', (output / 'src/libs/ecce.cpp').read_bytes())
            self.assertIn(b'fseeko(current_file_handler, 0, SEEK_END)', (output / 'src/modules/utils/player/Player.cpp').read_bytes())
            self.assertIn(b'v2_host_network_mac', (output / 'src/modules/utils/network/Network.cpp').read_bytes())
            self.assertIn(b'unsupported by the host simulator', (output / 'src/CommandShell.cpp').read_bytes())
            self.assertTrue(b'ERROR: break is unsupported by the host simulator' in
                            (output / 'src/CommandShell.cpp').read_bytes())
            self.assertIn(b'v2_sd_fopen(upload_filename.c_str(),', (output / 'src/Consoles.cpp').read_bytes())
            self.assertIn(b'V2SdFileStream fsin', (output / 'src/Consoles.cpp').read_bytes())
            self.assertIn(b'new V2SdFileStream(', (output / 'src/Consoles.cpp').read_bytes())
            self.assertEqual((output / 'src/CommandShell.cpp').read_bytes().count(b'V2SdFileStream fs'), 5)
            self.assertIn(b'Pin::has_external_pin(gpio)', (output / 'src/CommandShell.cpp').read_bytes())
            self.assertIn(b'reinterpret_cast<intptr_t>(param)', (output / 'src/Consoles.cpp').read_bytes())
            self.assertIn(b'physical USB and serial consoles are unavailable', (output / 'src/Consoles.cpp').read_bytes())
            if b'read_usb_configuration(cr)' in before['src/Consoles.cpp']:
                staged_console = (output / 'src/Consoles.cpp').read_bytes()
                self.assertNotIn(b'read_usb_configuration(cr)', staged_console)
                self.assertNotIn(b'usb_application_step(HAL_GetTick())', staged_console)
                self.assertIn(b'USB device and host functions are unsupported', staged_console)
            self.assertIn(b'physical USB and serial consoles are unavailable on the host\\n");',
                          (output / 'src/Consoles.cpp').read_bytes())

    def test_refuses_existing_output_and_firmware_tree(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'existing'
            output.mkdir()
            (output / 'keep').write_text('keep')
            result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                                     '--output', str(output)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual((output / 'keep').read_text(), 'keep')
        output = FIRMWARE / 'not-a-host-stage'
        result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                                 '--output', str(output)], capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(output.exists())

    def test_rejects_incompatible_source_without_publishing_overlay(self):
        for incompatible in ('src/CommandShell.cpp', 'src/Consoles.cpp', 'src/libs/MemoryPool.cpp', 'src/libs/SlowTicker.cpp', 'src/libs/OutputStream.h', 'src/libs/OutputStream.cpp', 'src/libs/MessageQueue.cpp', 'Hal/network/src/netstat.cpp', 'src/modules/tools/temperaturecontrol/TemperatureControl.cpp'):
            with self.subTest(incompatible=incompatible), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                firmware = root / 'firmware'
                for name in FILES:
                    target = firmware / name
                    target.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(FIRMWARE / name, target)
                (firmware / incompatible).write_text('incompatible firmware')
                output = root / 'overlay'
                result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(firmware),
                                         '--output', str(output)], capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(output.exists())

    def test_rejects_adapter_or_stager_changes_during_assembly(self):
        for target in ('stager', 'adapter', 'storage_adapter'):
            with self.subTest(target=target), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                root = root / 'firmware'
                shutil.copytree(ROOT / 'tools', root / 'tools')
                shutil.copytree(ROOT / 'host', root / 'host')
                changed = {'stager': root / 'tools/stage_v2_console.py',
                           'adapter': root / 'host/v2_host_startup.cpp',
                           'storage_adapter': root / 'host/storage/v2_fatfs_file.cpp'}[target]
                console = root / 'tools/stage_v2_console.py'
                with console.open('a') as stream:
                    stream.write(f'\nwith open({str(changed)!r}, "a") as f: f.write("\\n# changed\\n")\n')
                output = root / 'overlay'
                result = subprocess.run([sys.executable, str(root / 'tools/stage_v2_host.py'),
                    '--firmware', str(FIRMWARE), '--output', str(output)], capture_output=True, text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
