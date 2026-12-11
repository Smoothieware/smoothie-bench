#!/usr/bin/env python3
"""Stage the known V2 memory pool with native alignment and scheduler locking."""
import argparse
import hashlib
import json
from pathlib import Path
import re


HASHES = {
    'MemoryPool.cpp': 'cf1e807f64b37787e41ed33090f17e40f06d7fec254d0becae49eee2fe13cab5',
    'MemoryPool.h': 'f5ee43d0f84317bde2d9f81d3481288983e84577522751bff298ef69cb9f17e2',
}


def replace(text, old, new, count=1):
    if text.count(old) != count:
        raise ValueError('unsupported firmware memory pool layout')
    return text.replace(old, new)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source.parent.parent if source.name == 'libs' and source.parent.name == 'src' else source
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside the firmware source tree')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    digest = lambda data: hashlib.sha256(data).hexdigest()
    raw = {name: (source / name).read_bytes() for name in HASHES}
    if any(digest(raw[name]) != expected for name, expected in HASHES.items()):
        raise ValueError('unsupported firmware memory pool revision')
    header, cpp = raw['MemoryPool.h'].decode(), raw['MemoryPool.cpp'].decode()
    header = replace(header, '#include <cstddef>', '#include <cstddef>\n#include <new>')
    header = replace(header, '    return pool.alloc(nbytes);',
                     '    void *p = pool.alloc(nbytes);\n    if (!p) throw std::bad_alloc();\n    return p;', 2)
    scalar_delete = 'inline void  operator delete(void* p, MemoryPool& pool)\n{\n    pool.dealloc(p);\n}'
    header = replace(header, scalar_delete,
                     scalar_delete.replace('MemoryPool& pool)', 'MemoryPool& pool) noexcept') +
                     '\ninline void operator delete[](void* p, MemoryPool& pool) noexcept\n{\n    pool.dealloc(p);\n}')
    cpp = replace(cpp, '#include <cstring>', '#include <cstring>\n#include <cstdlib>\n#include <cstddef>\n#include <cstdint>\n#include <vector>')
    cpp = replace(cpp, 'void  operator delete(void* p)\n{', 'void  operator delete(void* p) noexcept\n{')
    cpp = replace(cpp, 'typedef struct __attribute__ ((packed))\n{',
                  'typedef struct alignas(std::max_align_t)\n{')
    cpp = replace(cpp, '    uint8_t data[];',
                  '    uint8_t padding[alignof(std::max_align_t) - sizeof(uint32_t)];\n    uint8_t data[];')
    cpp = replace(cpp, '} _poolregion;',
                  '} _poolregion;\nstatic_assert(offsetof(_poolregion, data) == sizeof(_poolregion), "pool header alignment");')
    cpp = replace(cpp, '    // clear it first',
                  '    if (!_base || reinterpret_cast<uintptr_t>(_base) % alignof(std::max_align_t) ||\n'
                  '        _size < 2 * sizeof(_poolregion) || _size > 0x7fffffffU ||\n'
                  '        _size % alignof(std::max_align_t)) std::abort();\n    // clear it first')
    cpp = replace(cpp, '    AutoLock lock();', '    AutoLock lock;', 2)
    cpp = replace(cpp, '    // nbytes = ceil(nbytes / 4) * 4\n    if (nbytes & 3)\n        nbytes += 4 - (nbytes & 3);',
                  '    constexpr size_t alignment = alignof(std::max_align_t);\n'
                  '    if (nbytes > 0x7fffffffU - sizeof(_poolregion) - (alignment - 1)) return nullptr;\n'
                  '    if (!nbytes) nbytes = 1;\n'
                  '    nbytes = (nbytes + alignment - 1) & ~(alignment - 1);')
    cpp = replace(cpp, '            if (p->next > nsize)',
                  '            if (p->next - nsize >= sizeof(_poolregion) + alignof(std::max_align_t))')
    cpp = replace(cpp, '__asm("bkpt #0");', 'std::abort();', 3)
    cpp = replace(cpp, 'void MemoryPool::dealloc(void* d)\n{\n    AutoLock lock;',
                  'void MemoryPool::dealloc(void* d)\n{\n    if (!d) return;\n    AutoLock lock;')
    debug = '''void MemoryPool::debug(OutputStream& os)
{
    struct Chunk { void *address; uint32_t offset; uint32_t length; bool used; };
    std::vector<Chunk> chunks;
    try {
        // Reserve outside the scheduler lock: push_back cannot allocate inside it.
        chunks.reserve(size / sizeof(_poolregion));
    } catch (const std::exception &) {
        os.printf("Memory pool diagnostics unavailable: out of memory\\n");
        return;
    }
    uint32_t total = 0, free_bytes = 0;
    {
        AutoLock lock;
        auto *p = reinterpret_cast<_poolregion *>(base);
        while (true) {
            uint32_t position = offset(p);
            uint32_t length = p->next;
            if (length < sizeof(_poolregion) || length > size - position || chunks.size() == chunks.capacity())
                std::abort();
            chunks.push_back({p, position, length, p->used != 0});
            total += length;
            if (!p->used) free_bytes += length;
            if (position + length == size) break;
            p = reinterpret_cast<_poolregion *>(reinterpret_cast<uint8_t *>(p) + length);
        }
    }
    // Output can block, so perform it only after resuming the scheduler.
    os.printf("Start: %u bytes MemoryPool at %p\\n", size, base);
    for (const auto &chunk : chunks)
        os.printf("\\tChunk at %p (%4u): %s, %u bytes\\n", chunk.address, chunk.offset,
                  chunk.used ? "used" : "free", chunk.length);
    os.printf("End: total %u bytes, free: %u bytes\\n", total, free_bytes);
}'''
    cpp, count = re.subn(r'^void MemoryPool::debug\(OutputStream& os\)\n\{.*?^\}',
                         lambda _: debug, cpp, flags=re.M | re.S)
    if count != 1:
        raise ValueError('unsupported memory pool diagnostics layout')
    cpp = replace(cpp, 'uint32_t MemoryPool::available()\n{',
                  'uint32_t MemoryPool::available()\n{\n    AutoLock lock;')
    cpp = replace(cpp, '    return ((p >= base) && (p < (void*) (((uint8_t*) base) + size)));',
                  '    auto address = reinterpret_cast<uintptr_t>(p);\n'
                  '    auto start = reinterpret_cast<uintptr_t>(base);\n'
                  '    return address >= start && address - start < size;')
    cpp = replace(cpp, '\n\n#define offset(x)',
                  '\n\nvoid operator delete(void* p, size_t) noexcept { ::operator delete(p); }\n'
                  'void operator delete[](void* p) noexcept { ::operator delete(p); }\n'
                  'void operator delete[](void* p, size_t) noexcept { ::operator delete(p); }\n'
                  '\n#define offset(x)')
    output.mkdir(parents=True)
    (output / 'MemoryPool.h').write_text(header)
    (output / 'MemoryPool.cpp').write_text(cpp)
    (output / 'inputs.json').write_text(json.dumps({'firmware': {name: digest(data) for name, data in raw.items()},
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
