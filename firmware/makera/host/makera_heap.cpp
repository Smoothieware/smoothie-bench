// The host has its own allocator: the board's heap report reads as empty, and
// the debugger hooks have nothing to do.
#include "heap/heap_debug.h"
#include "heap/heap_5.h"

extern "C" {
void __mriPlatform_EnteringDebuggerHook() {}
void __mriPlatform_LeavingDebuggerHook() {}
void vPortGetHeapStats(HeapStats_t* stats) { *stats = HeapStats_t{}; }
bool heapVisitAreas(HeapAreaVisitor_t, void*, HeapLayoutStats_t* stats)
{
    if (stats) *stats = HeapLayoutStats_t{};
    return true;
}
}
extern "C" {
void set_high_on_debug(int, int) {}
void set_low_on_debug(int, int) {}
}
