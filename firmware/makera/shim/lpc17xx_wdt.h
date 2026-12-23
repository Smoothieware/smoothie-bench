// The watchdog cannot reset the host process: the calls do nothing.
#pragma once
#include "makera_hw.h"
#define WDT_CLKSRC_IRC 0
#define WDT_MODE_INT_ONLY 0
#define WDT_MODE_RESET 1
static inline void WDT_Init(int, int) {}
static inline void WDT_Start(uint32_t) {}
static inline void WDT_Feed() {}
static inline void WDT_ClrTimeOutFlag() {}
static inline void WDT_UpdateTimeOut(uint32_t) {}
static inline uint32_t WDT_GetCurrentCount() { return 0; }
