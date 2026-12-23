// The SD card is a host folder (libs/FirmwareFileSystem.cpp).
#pragma once
#include "PinNames.h"
class SDFileSystem {
public:
    SDFileSystem(PinName, PinName, PinName, PinName, int) {}
    int disk_initialize() { return 0; }
};
