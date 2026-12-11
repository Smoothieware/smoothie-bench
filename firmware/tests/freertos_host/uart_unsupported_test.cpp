#include "Uart.h"

int main()
{
    return UART::getInstance(0) == nullptr && UART::getInstance(-1) == nullptr ? 0 : 1;
}
