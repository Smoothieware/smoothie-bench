// The virtual LPC1768: registers, interrupt delivery, virtual time, the mbed
// classes and the settings EEPROM. Single threaded: "interrupts" run when time
// advances, which happens in us_ticker_read(), the wait functions, __WFI and
// the main loop.
#include "makera_host.h"

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <fstream>
#include <unistd.h>
#include <vector>

#include "adc.h"

extern "C" void TIMER0_IRQHandler(void);
extern "C" void TIMER1_IRQHandler(void);
extern "C" void TIMER2_IRQHandler(void);
extern "C" void PendSV_Handler(void);

LPC_GPIO_TypeDef mk_gpio[5] = {
    {0, 0, 0, {0, true}, {0, false}}, {0, 0, 0, {1, true}, {1, false}}, {0, 0, 0, {2, true}, {2, false}},
    {0, 0, 0, {3, true}, {3, false}}, {0, 0, 0, {4, true}, {4, false}}};
LPC_TIM_TypeDef mk_tim[4];
LPC_SC_TypeDef mk_sc;
LPC_PINCON_TypeDef mk_pincon;
LPC_ADC_TypeDef mk_adc;
LPC_PWM_TypeDef mk_pwm1;
LPC_UART_TypeDef mk_uart[4];
LPC_WDT_TypeDef mk_wdt;
LPC_GPIOINT_TypeDef mk_gpioint;
MkScb mk_scb;
uint32_t SystemCoreClock = 96000000;
void SystemInit(void) {}

namespace {
uint64_t now = 0;
bool interrupts_on = true;
bool in_handler = false;
bool nvic[16];
bool pendsv = false;
uint64_t next_step = 0, next_slow = 0, next_millisecond = 1000;
char** arguments = nullptr;

struct Input { bool driven{false}, level{false}; };
Input inputs[mk::pin_count];

struct Software { mbed::Ticker* owner; uint64_t due; uint32_t period; std::function<void()> call; };
std::vector<Software>& software() { static std::vector<Software> v; return v; }
std::vector<mbed::InterruptIn*>& interrupt_pins() { static std::vector<mbed::InterruptIn*> v; return v; }
std::vector<mbed::Serial*>& serials() { static std::vector<mbed::Serial*> v; return v; }
std::deque<uint8_t> received[2];

struct Channel { bool enabled{false}; };
Channel adc_channels[8];
void (*adc_handler)(int, uint32_t) = nullptr;

uint64_t timer_period(const LPC_TIM_TypeDef& timer)
{
    const uint64_t ticks_per_us = SystemCoreClock / 4 / 1000000;
    return std::max<uint64_t>(1, timer.MR0 / ticks_per_us);
}
bool step_running() { return nvic[TIMER0_IRQn] && mk_tim[0].TCR == 1; }
bool slow_running() { return nvic[TIMER2_IRQn] && mk_tim[2].TCR == 1; }

void run_pended()
{
    while (pendsv) {
        pendsv = false;
        PendSV_Handler();
    }
}

template <typename F> void as_interrupt(F&& f)
{
    in_handler = true;
    f();
    run_pended();
    in_handler = false;
}

uint64_t next_event()
{
    uint64_t due = next_millisecond;
    if (step_running()) due = std::min(due, next_step);
    if (slow_running()) due = std::min(due, next_slow);
    for (const auto& s : software()) due = std::min(due, s.due);
    return due;
}

void run_due()
{
    if (step_running() && next_step <= now) {
        next_step = now + timer_period(mk_tim[0]);
        as_interrupt([] { TIMER0_IRQHandler(); TIMER1_IRQHandler(); });   // step, then end the pulse
    } else if (!step_running()) {
        next_step = now + timer_period(mk_tim[0]);
    }
    if (slow_running() && next_slow <= now) {
        next_slow = now + timer_period(mk_tim[2]);
        as_interrupt([] { TIMER2_IRQHandler(); });
    }
    for (size_t i = 0; i < software().size();) {
        if (software()[i].due > now) { ++i; continue; }
        const auto call = software()[i].call;
        if (software()[i].period == 0) software().erase(software().begin() + i);
        else software()[i++].due = now + software()[i].period;
        as_interrupt(call);
    }
    if (next_millisecond <= now) {
        next_millisecond = now + 1000;
        as_interrupt([] {
            for (int channel = 0; channel < 8; ++channel)
                if (adc_channels[channel].enabled && adc_handler) adc_handler(channel, static_cast<uint32_t>(mk::adc_sample(channel)) << 4);
            mk::periph_tick();
        });
        mk::bench_poll();
        mk::net_poll(0);
    }
}
}

namespace mk {
uint64_t now_us() { return now; }

void advance(uint64_t us)
{
    const uint64_t target = now + us;
    // Inside a handler, or with interrupts masked, the clock moves but nothing preempts.
    if (in_handler || !interrupts_on) { now = target; return; }
    for (;;) {
        const uint64_t due = next_event();
        const uint64_t stop = std::min(due, target);
        while (stop > bench_pace_limit() || bench_blocked()) bench_wait();
        now = std::max(now, stop);
        if (due > target) break;
        run_due();
    }
}

std::string pin_name(int index) { return "P" + std::to_string(index / 32) + "." + std::to_string(index % 32); }
bool pin_is_output(int index) { return (mk_gpio[index / 32].FIODIR >> (index % 32)) & 1u; }
bool pin_level(int index) { return (mk_gpio[index / 32].FIOPIN >> (index % 32)) & 1u; }

// An input nobody drives reads its pull resistor (up after reset on an LPC17xx).
void rest_input(int index, bool level)
{
    auto& port = mk_gpio[index / 32];
    const uint32_t bit = 1u << (index % 32);
    if (inputs[index].driven || (port.FIODIR & bit)) return;
    if (level) port.FIOPIN |= bit;
    else port.FIOPIN &= ~bit;
}

void drive_input(int index, bool level)
{
    const bool before = pin_level(index);
    inputs[index] = {true, level};
    auto& port = mk_gpio[index / 32];
    if (level) port.FIOPIN |= 1u << (index % 32);
    else port.FIOPIN &= ~(1u << (index % 32));
    if (!before && level)
        for (auto* pin : interrupt_pins())
            if (static_cast<int>(pin->pin()) == index && pin->rise_) as_interrupt(pin->rise_);
}
void release_input(int index) { inputs[index].driven = false; }

void serial_receive(int port, const uint8_t* data, size_t size)
{
    received[port].insert(received[port].end(), data, data + size);
}
bool serial_take(uint8_t& byte)
{
    if (received[Console].empty()) return false;
    byte = received[Console].front();
    received[Console].pop_front();
    return true;
}

void set_arguments(char** argv) { arguments = argv; }
}

void MkGpioWrite::operator=(uint32_t mask) const
{
    auto& gpio = mk_gpio[port];
    const uint32_t before = gpio.FIOPIN;
    const uint32_t after = level ? (before | mask) : (before & ~mask);
    if (after == before) return;
    gpio.FIOPIN = after;
    for (uint32_t changed = before ^ after; changed; changed &= changed - 1) {
        const int index = port * 32 + __builtin_ctz(changed);
        const bool value = (after >> (index % 32)) & 1u;
        mk::bench_pin_written(index, value);
        mk::periph_pin_written(index, value);
    }
}

void mk_irq_enable(bool on) { interrupts_on = on; }
bool mk_irq_enabled() { return interrupts_on; }
void mk_nvic_enable(IRQn_Type irq, bool on)
{
    if (irq >= 0 && irq < 16) nvic[irq] = on;
}
void mk_irq_pend(IRQn_Type irq)
{
    if (irq != PendSV_IRQn) return;
    pendsv = true;
    if (!in_handler) as_interrupt([] {});
}
void mk_wait_for_interrupt()
{
    const uint64_t due = next_event();
    mk::advance(due > now ? due - now : 1);
}
void mk_system_reset()
{
    std::fflush(nullptr);
    if (arguments) ::execv("/proc/self/exe", arguments);
    std::_Exit(70);
}

extern "C" {
uint32_t us_ticker_read(void)
{
    mk::advance(1);
    return static_cast<uint32_t>(now);
}
void wait(float seconds) { mk::advance(static_cast<uint64_t>(seconds * 1e6f)); }
void wait_ms(int ms) { mk::advance(static_cast<uint64_t>(ms) * 1000); }
void wait_us(int us) { mk::advance(static_cast<uint64_t>(us)); }
}

// ---- mbed classes -----------------------------------------------------------------------------
namespace mbed {
void Ticker::attach_us(std::function<void()> call, uint32_t us)
{
    detach();
    software().push_back({this, now + std::max<uint32_t>(us, 1), once_ ? 0 : std::max<uint32_t>(us, 1), std::move(call)});
}
void Ticker::detach()
{
    auto& v = software();
    v.erase(std::remove_if(v.begin(), v.end(), [this](const Software& s) { return s.owner == this; }), v.end());
}

PwmOut::PwmOut(PinName pin) : pin_(pin) {}
void PwmOut::period(float seconds)
{
    period_ = seconds;
    mk::periph_pwm_written(pin_, duty_, frequency());
}
void PwmOut::write(float duty)
{
    const float clamped = std::min(1.0f, std::max(0.0f, duty));
    if (clamped == duty_) return;
    duty_ = clamped;
    mk::periph_pwm_written(pin_, duty_, frequency());
}

InterruptIn::InterruptIn(PinName pin) : pin_(pin) { interrupt_pins().push_back(this); }
InterruptIn::~InterruptIn()
{
    auto& v = interrupt_pins();
    v.erase(std::remove(v.begin(), v.end(), this), v.end());
}
int InterruptIn::read() { return mk::pin_level(pin_); }

Serial::Serial(PinName tx, PinName) : port_(tx == P0_2 ? mk::Probe : mk::Console) { serials().push_back(this); }
Serial::~Serial()
{
    auto& v = serials();
    v.erase(std::remove(v.begin(), v.end(), this), v.end());
}
int Serial::putc(int c)
{
    mk::serial_sent(port_, static_cast<uint8_t>(c));
    return c;
}
int Serial::readable() { return !received[port_].empty(); }
int Serial::getc()
{
    while (received[port_].empty()) mk::advance(1000);
    const uint8_t byte = received[port_].front();
    received[port_].pop_front();
    return byte;
}

ADC::ADC(int, int) {}
void ADC::setup(PinName pin, int state)
{
    const int channel = _pin_to_channel(pin);
    if (channel >= 0) adc_channels[channel].enabled = state != 0;
}
void ADC::append(void (*handler)(int, uint32_t)) { adc_handler = handler; }
int ADC::_pin_to_channel(PinName pin)
{
    switch (static_cast<int>(pin)) {
        case p15: return 0; case p16: return 1; case p17: return 2; case p18: return 3; case p19: return 4; case p20: return 5;
        default: return 0;
    }
}
}

// The receive interrupt of the simulated UARTs: called by the network poll.
namespace mk {
void serial_interrupts()
{
    for (auto* serial : serials())
        if (!received[serial->port()].empty() && serial->rx_ && interrupts_on) as_interrupt(serial->rx_);
}
}

// ---- I2C settings EEPROM (24C256 addressing) ---------------------------------------------------
namespace {
std::string eeprom_file;
std::vector<uint8_t> eeprom(32768, 0xff);
enum class Phase { Idle, Device, AddressHigh, AddressLow, Write, Read };
Phase phase = Phase::Idle;
uint16_t address = 0;
bool written = false;
}
namespace mk {
void set_eeprom_file(const std::string& path)
{
    eeprom_file = path;
    std::ifstream in(path, std::ios::binary);
    if (in) in.read(reinterpret_cast<char*>(eeprom.data()), static_cast<std::streamsize>(eeprom.size()));
}
}
namespace mbed {
void I2C::start() { phase = Phase::Device; }
void I2C::stop()
{
    phase = Phase::Idle;
    if (!written || eeprom_file.empty()) return;
    written = false;
    const std::string staged = eeprom_file + ".new";
    {
        std::ofstream out(staged, std::ios::binary | std::ios::trunc);
        out.write(reinterpret_cast<const char*>(eeprom.data()), static_cast<std::streamsize>(eeprom.size()));
        if (!out) return;
    }
    std::rename(staged.c_str(), eeprom_file.c_str());
}
int I2C::write(int byte)
{
    switch (phase) {
        case Phase::Device:
            if ((byte & 0xfe) != 0xa0) return 0;
            phase = (byte & 1) ? Phase::Read : Phase::AddressHigh;
            break;
        case Phase::AddressHigh: address = static_cast<uint16_t>((byte & 0x7f) << 8); phase = Phase::AddressLow; break;
        case Phase::AddressLow: address = static_cast<uint16_t>(address | (byte & 0xff)); phase = Phase::Write; break;
        case Phase::Write: eeprom[address] = static_cast<uint8_t>(byte); address = (address + 1) % eeprom.size(); written = true; break;
        default: return 0;
    }
    return 1;
}
int I2C::read(int)
{
    const uint8_t value = eeprom[address];
    address = (address + 1) % eeprom.size();
    return value;
}
}
