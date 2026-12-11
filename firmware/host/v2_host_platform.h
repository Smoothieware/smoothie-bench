#pragma once
#include <cmath>
using std::isinf;
#define BUILD_TARGET "HOST_EXPERIMENT"
#define TICKS2MS(xTicks) (((xTicks) * 1000.0F) / configTICK_RATE_HZ)
extern unsigned int SystemCoreClock;
extern "C" void __disable_irq();
void benchmark_timer_init();
