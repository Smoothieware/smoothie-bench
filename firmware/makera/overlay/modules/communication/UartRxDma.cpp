// The Z1's DMA console receiver, fed by the host console queue.
#include "UartRxDma.h"
#include "makera_host.h"

namespace uart2_rx_dma {
void initialize() {}
bool try_get(uint8_t& byte) { return mk::serial_take(byte); }
bool take_error() { return false; }
}
