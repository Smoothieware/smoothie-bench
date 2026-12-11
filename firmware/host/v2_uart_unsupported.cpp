#include "Uart.h"
#include <cstdio>

UART *UART::getInstance(int channel)
{
    std::printf("ERROR: auxiliary UART channel %d is unsupported in the host simulator\n", channel);
    return nullptr;
}

bool UART::init(settings_t)
{
    std::printf("ERROR: auxiliary UART initialization is unsupported in the host simulator\n");
    return false;
}

size_t UART::read(uint8_t *, uint16_t, uint32_t) { return 0; }
size_t UART::write(uint8_t *, uint16_t, uint32_t) { return 0; }
