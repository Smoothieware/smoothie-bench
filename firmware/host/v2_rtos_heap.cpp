#include "FreeRTOSConfig.h"

#include <cstddef>
#include <cstdlib>
#include <limits>
#include <pthread.h>
#include <signal.h>

namespace {
// The limit accounts for requested RTOS allocations, not all host allocations
// or allocator overhead. It is a host configuration, not physical board RAM.
constexpr std::size_t capacity = configTOTAL_HEAP_SIZE;
struct alignas(std::max_align_t) Allocation { std::size_t size; };
pthread_mutex_t heap_mutex = PTHREAD_MUTEX_INITIALIZER;
std::size_t used = 0;
std::size_t minimum_free = capacity;

// The POSIX FreeRTOS port switches tasks from SIGALRM. A suspended task
// cannot retain this mutex while the next task attempts an allocation.
struct HeapLock {
    sigset_t previous;
    HeapLock() {
        sigset_t blocked;
        sigemptyset(&blocked);
        sigaddset(&blocked, SIGALRM);
        if (pthread_sigmask(SIG_BLOCK, &blocked, &previous) != 0 ||
            pthread_mutex_lock(&heap_mutex) != 0) std::abort();
    }
    ~HeapLock() {
        if (pthread_mutex_unlock(&heap_mutex) != 0 ||
            pthread_sigmask(SIG_SETMASK, &previous, nullptr) != 0) std::abort();
    }
};
}

extern "C" void *pvPortMalloc(std::size_t size)
{
    if (size == 0 || size > std::numeric_limits<std::size_t>::max() - sizeof(Allocation)) return nullptr;
    HeapLock lock;
    if (size > capacity - used) return nullptr;
    auto *allocation = static_cast<Allocation *>(std::malloc(sizeof(Allocation) + size));
    if (allocation) {
        allocation->size = size;
        used += size;
        if (capacity - used < minimum_free) minimum_free = capacity - used;
    }
    return allocation ? allocation + 1 : nullptr;
}

extern "C" void vPortFree(void *pointer)
{
    if (!pointer) return;
    auto *allocation = static_cast<Allocation *>(pointer) - 1;
    HeapLock lock;
    used -= allocation->size;
    std::free(allocation);
}

extern "C" std::size_t xPortGetFreeHeapSize(void)
{
    HeapLock lock;
    return capacity - used;
}

extern "C" std::size_t xPortGetMinimumEverFreeHeapSize(void)
{
    HeapLock lock;
    return minimum_free;
}
