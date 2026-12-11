"""Extract the actual staged startup function for a focused integration test."""
from pathlib import Path
import sys

source = Path(sys.argv[1]).read_text()
start = 'extern "C" int setup_network_hal();'
end = '\nextern "C" const char *pcApplicationHostnameHook'
if source.count(start) != 1 or source.count(end) != 1:
    raise ValueError('unsupported staged network source')
Path(sys.argv[2]).write_text('#include <cstdio>\n' + source.split(start, 1)[1].split(end, 1)[0])
