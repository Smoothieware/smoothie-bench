import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
FIRMWARE = Path(os.environ['SMOOTHIE_V2_FIRMWARE'])
TOOL = ROOT / 'tools/stage_v2_network_config.py'


class NetworkConfigStaging(unittest.TestCase):
    def test_host_tap_uses_software_checksums_and_retains_firmware_dhcp_hooks(self):
        source = FIRMWARE / 'Hal/network/include/FreeRTOSIPConfig.h'
        original = source.read_bytes()
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'out'
            result = subprocess.run([sys.executable, str(TOOL), '--source', str(source),
                                     '--output', str(output)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            config = (output / source.name).read_text()
            for option in ('ipconfigDRIVER_INCLUDED_TX_IP_CHECKSUM', 'ipconfigDRIVER_INCLUDED_RX_IP_CHECKSUM',
                           'ipconfigZERO_COPY_RX_DRIVER', 'ipconfigZERO_COPY_TX_DRIVER'):
                self.assertRegex(config, rf'(?m)^#define\s+{option}\s+0\s*$')
            for option in ('ipconfigDHCP_REGISTER_HOSTNAME', 'ipconfigUSE_DHCP_HOOK'):
                self.assertRegex(config, rf'(?m)^#define\s+{option}\s+1\s*$')
            self.assertEqual(source.read_bytes(), original)

    def test_rejects_incompatible_config_without_creating_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'FreeRTOSIPConfig.h'
            source.write_text('#define ipconfigZERO_COPY_RX_DRIVER 0\n')
            output = root / 'out'
            result = subprocess.run([sys.executable, str(TOOL), '--source', str(source),
                                     '--output', str(output)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(output.exists())
