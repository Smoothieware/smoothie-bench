#include "Pin.h"
#include "leds.h"

int main()
{
    if (!Board_LED_Init()) return 1;
    bool level = true;
    if (!Pin::external_level("PH9", level) || level || Board_LED_Test(0)) return 2;
    Board_LED_Set(0, true);
    if (!Pin::external_level("PH9", level) || !level || !Board_LED_Test(0)) return 3;
    Board_LED_Toggle(0);
    if (!Pin::external_level("PH9", level) || level || Board_LED_Test(0)) return 4;
    Board_LED_Set(99, true);
    return Board_LED_Test(99) ? 5 : 0;
}
