"""Extract the staged firmware's actual configuration opening path."""
from pathlib import Path
import sys

source = Path(sys.argv[1]).read_text()
start = '        auto config = smoothie::server::open_sd_file(v2_host_sd_root()'
end = '        ConfigReader cr(fs);'
if source.count(start) != 1 or source.count(end) != 1:
    raise ValueError('unsupported staged startup configuration path')
Path(sys.argv[2]).write_text(start + source.split(start, 1)[1].split(end, 1)[0] + end + '\n')
