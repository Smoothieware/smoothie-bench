import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

TOOL = Path(__file__).resolve().parents[1] / 'tools/stage_v2_registry.py'
FIRMWARE = Path(os.environ['SMOOTHIE_V2_SRC'])


class RegistryStaging(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.source = self.root / 'source'
        self.source.mkdir()
        for name in ('Module.h', 'main.cpp'):
            shutil.copyfile(FIRMWARE / name, self.source / name)

    def run_tool(self, source, output):
        return subprocess.run([sys.executable, str(TOOL), '--source', str(source), '--output', str(output)],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)

    def test_stages_without_mutating_source_and_records_input_digests(self):
        before = {p.name: p.read_bytes() for p in self.source.iterdir()}
        result = self.run_tool(self.source, self.root / 'stage')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(before, {p.name: p.read_bytes() for p in self.source.iterdir()})
        manifest = json.loads((self.root / 'stage/inputs.json').read_text())
        self.assertEqual(manifest['firmware'], {name: hashlib.sha256(data).hexdigest() for name, data in before.items()})
        self.assertEqual(manifest['stager'], hashlib.sha256(TOOL.read_bytes()).hexdigest())
        helper = TOOL.parents[1] / 'host/v2_module_registry.cpp'
        self.assertEqual(manifest['registry_adapter'], hashlib.sha256(helper.read_bytes()).hexdigest())
        startup = TOOL.parents[1] / 'host/v2_host_startup.cpp'
        self.assertEqual(manifest['startup_adapter'], hashlib.sha256(startup.read_bytes()).hexdigest())
        mac_parser = TOOL.parents[1] / 'host/network/mac_address.h'
        self.assertEqual(manifest['mac_parser'], hashlib.sha256(mac_parser.read_bytes()).hexdigest())

    def test_rejects_incompatible_source_before_creating_output(self):
        header = self.source / 'Module.h'
        header.write_text(header.read_text().replace('REGISTER_MODULE(n, m)', 'CHANGED_MODULE(n, m)'))
        result = self.run_tool(self.source, self.root / 'stage')
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.root / 'stage').exists())

    def test_firmware_startup_requires_host_network_preparation_before_hardware(self):
        result = self.run_tool(self.source, self.root / 'stage')
        self.assertEqual(result.returncode, 0, result.stderr)
        main = (self.root / 'stage/main.cpp').read_text()
        entry = main[main.index('int main(int argc, char *argv[])'):]
        self.assertLess(entry.index('v2_host_startup_prepare(argc, argv)'),
                        entry.index('Board_LED_Init();'))
        self.assertIn('if (!v2_host_start_timer_driver())', main)
        self.assertLess(main.index('Adc::post_config_setup()'), main.index('v2_configure_thermal_feedback(cr)'))
        self.assertLess(main.index('v2_configure_thermal_feedback(cr)'), main.index('config_buffer.close()'))

    def test_startup_reads_configuration_from_confined_instance_sd_descriptor(self):
        result = self.run_tool(self.source, self.root / 'stage')
        self.assertEqual(result.returncode, 0, result.stderr)
        main = (self.root / 'stage/main.cpp').read_text()
        self.assertIn('open_sd_file(v2_host_sd_root()', main)
        self.assertNotIn('fs.open("/sd/config.ini"', main)
        extracted = self.root / 'sd_config.inc'
        result = subprocess.run([sys.executable, str(TOOL.parents[1] / 'tests/v2_sd_config_extract.py'),
                                 str(self.root / 'stage/main.cpp'), str(extracted)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('ConfigReader cr(fs)', extracted.read_text())

    def test_never_overwrites_source_or_existing_output(self):
        header = (self.source / 'Module.h').read_bytes()
        self.assertNotEqual(self.run_tool(self.source, self.source / 'nested').returncode, 0)
        self.assertEqual((self.source / 'Module.h').read_bytes(), header)
        occupied = self.root / 'occupied'
        occupied.mkdir()
        (occupied / 'keep').write_text('unchanged')
        self.assertNotEqual(self.run_tool(self.source, occupied).returncode, 0)
        self.assertEqual((occupied / 'keep').read_text(), 'unchanged')

    def test_rejects_output_elsewhere_in_firmware_checkout(self):
        firmware = self.root / 'Firmware'
        source = firmware / 'src'
        source.mkdir(parents=True)
        for name in ('Module.h', 'main.cpp'):
            shutil.copyfile(self.source / name, source / name)
        output = firmware / 'host-output'
        self.assertNotEqual(self.run_tool(source, output).returncode, 0)
        self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
