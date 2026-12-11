#include <cstdint>
extern "C" {
#include "FreeRTOS.h"
#include "FreeRTOS_IP.h"
}

static uint8_t ucIPAddress[4]{}, ucNetMask[4]{}, ucGatewayAddress[4]{}, ucDNSServerAddress[4]{};
static uint8_t ucMACAddress[6]{};
extern "C" int setup_network_hal();
class Network { public: bool start(); };
#include "network_start.inc"

extern "C" int test_firmware_network_start() { return Network().start() ? 1 : 0; }

// Use the same explicit test-only kernel boundary as frame-service tests.
#include "frame_tap_ioctl_fixture.cpp"
