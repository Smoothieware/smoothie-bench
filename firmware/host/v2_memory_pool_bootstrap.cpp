#include "MemoryPool.h"

#include <cstddef>
#include <cstdint>
#include <new>

MemoryPool *_DTCMRAM = nullptr;
MemoryPool *_SRAM_1 = nullptr;

namespace {
// Host-sized arenas are intentionally independent of the physical board's
// remaining RAM. They are process-local and live until process termination.
constexpr std::size_t arena_size = 1024 * 1024;
alignas(std::max_align_t) std::uint8_t dtcm_arena[arena_size];
alignas(std::max_align_t) std::uint8_t sram_arena[arena_size];
alignas(MemoryPool) std::uint8_t dtcm_pool_storage[sizeof(MemoryPool)];
alignas(MemoryPool) std::uint8_t sram_pool_storage[sizeof(MemoryPool)];

void initialize_pools()
{
    _DTCMRAM = ::new (dtcm_pool_storage) MemoryPool(dtcm_arena, sizeof(dtcm_arena));
    _SRAM_1 = ::new (sram_pool_storage) MemoryPool(sram_arena, sizeof(sram_arena));
}

// The firmware initializes its arenas before static constructors. Linux
// executable preinitializers provide that ordering without touching firmware.
__attribute__((section(".preinit_array"), used))
void (*const initialize_before_constructors)() = initialize_pools;
}
