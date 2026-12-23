// Contract between the parts of the Makera host layer: the virtual hardware
// (makera_hw.cpp), the bench channel (makera_bench.cpp), the machine-side
// peripherals (makera_periph.cpp) and the entry point (makera_main.cpp).
#pragma once
#include <cstdint>
#include <string>

#include "makera_hw.h"

namespace mk {

// Virtual time in microseconds since the board started.
uint64_t now_us();
// Let time pass; timers, the ADC and the host channels run on the way.
void advance(uint64_t us);

// GPIO numbering used on the bench wire: port * 32 + bit.
constexpr int pin_count = 160;
std::string pin_name(int index);                 // "P1.26"
void drive_input(int index, bool level);         // what the outside world puts on a pin
void rest_input(int index, bool level);          // the pull resistor, while nothing drives the pin
void release_input(int index);                   // back to the idle level
bool pin_level(int index);
bool pin_is_output(int index);

// Console bytes. Port 0 is the main UART, port 1 the wireless probe.
enum SerialPort { Console = 0, Probe = 1 };
void serial_receive(int port, const uint8_t* data, size_t size);
bool serial_take(uint8_t& byte);                 // Z1 DMA receiver: pull one console byte

// Hooks implemented by the other parts.
void bench_pin_written(int index, bool level);
uint64_t bench_pace_limit();
bool bench_blocked();
void bench_wait();                               // block until the bench says something
void bench_poll();                               // called every millisecond of board time
void serial_sent(int port, uint8_t byte);
void periph_start();                           // rest the safety inputs; after init()
void net_poll(int timeout_ms);
void net_send(uint8_t byte);                     // console output to the connected hosts
uint16_t adc_sample(int channel);
void periph_pin_written(int index, bool level);
void periph_pwm_written(int pin, float duty, float frequency);
void periph_tick();                              // every millisecond of board time
float pwm_duty(int pin);                         // last duty written, 0 if never

void set_eeprom_file(const std::string& path);
void set_arguments(char** argv);
void serial_interrupts();

}
