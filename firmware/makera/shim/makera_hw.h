// Host stand-in for the LPC1768 chip and the mbed library, for the Makera (Smoothie V1) firmware.
// Adapted from smoothie-sim's shim/sim_hw.h. Time is virtual: it advances only inside this layer
// (see host/makera_hw.cpp), and the bench decides how far it may go.
#pragma once
#define infinityf() __builtin_inff()
#define __NVIC_PRIO_BITS 5
#include <stdint.h>
#include <stddef.h>
#include <string>
#include <vector>
#include <functional>
#include <algorithm>

#define MRI_ENABLE 0
#define __IO volatile
#define __I volatile const
#define __O volatile

extern "C" {
uint32_t us_ticker_read(void);
void wait(float seconds);
void wait_ms(int ms);
void wait_us(int us);
}
extern uint32_t SystemCoreClock;
void SystemInit(void);

// Writes to FIOSET / FIOCLR change FIOPIN, as on the chip.
struct MkGpioWrite {
    uint8_t port; bool level;
    void operator=(uint32_t mask) const;
};
struct LPC_GPIO_TypeDef { uint32_t FIODIR, FIOMASK, FIOPIN; MkGpioWrite FIOSET, FIOCLR; };
struct LPC_TIM_TypeDef { uint32_t IR, TCR, TC, PR, PC, MCR, MR0, MR1, MR2, MR3, CCR, CR0, CR1, EMR, CTCR; };
struct LPC_SC_TypeDef { uint32_t PCONP, PCLKSEL0, PCLKSEL1, PCON, CLKSRCSEL, CCLKCFG, PLL0CON, PLL0CFG, PLL0STAT, PLL0FEED, EXTINT, EXTMODE, EXTPOLAR; };
struct LPC_PINCON_TypeDef {
    uint32_t PINSEL0, PINSEL1, PINSEL2, PINSEL3, PINSEL4, PINSEL5, PINSEL6, PINSEL7, PINSEL8, PINSEL9, PINSEL10;
    uint32_t PINMODE0, PINMODE1, PINMODE2, PINMODE3, PINMODE4, PINMODE5, PINMODE6, PINMODE7, PINMODE8, PINMODE9;
    uint32_t PINMODE_OD0, PINMODE_OD1, PINMODE_OD2, PINMODE_OD3, PINMODE_OD4;
};
struct LPC_ADC_TypeDef { uint32_t ADCR, ADGDR, ADINTEN, ADDR[8], ADSTAT; };
struct LPC_PWM_TypeDef { uint32_t IR, TCR, TC, PR, PC, MCR, MR0, MR1, MR2, MR3, MR4, MR5, MR6, LER, PCR, CTCR; };
struct LPC_UART_TypeDef { uint32_t dummy; };
struct LPC_WDT_TypeDef { uint32_t WDMOD, WDTC, WDFEED, WDTV, WDCLKSEL; };
struct LPC_GPIOINT_TypeDef { uint32_t IntStatus, IO0IntStatR, IO0IntStatF, IO0IntClr, IO0IntEnR, IO0IntEnF, IO2IntStatR, IO2IntStatF, IO2IntClr, IO2IntEnR, IO2IntEnF; };

extern LPC_GPIO_TypeDef mk_gpio[5];
extern LPC_TIM_TypeDef mk_tim[4];
extern LPC_SC_TypeDef mk_sc;
extern LPC_PINCON_TypeDef mk_pincon;
extern LPC_ADC_TypeDef mk_adc;
extern LPC_PWM_TypeDef mk_pwm1;
extern LPC_UART_TypeDef mk_uart[4];
extern LPC_WDT_TypeDef mk_wdt;
extern LPC_GPIOINT_TypeDef mk_gpioint;
#define LPC_GPIO0 (&mk_gpio[0])
#define LPC_GPIO1 (&mk_gpio[1])
#define LPC_GPIO2 (&mk_gpio[2])
#define LPC_GPIO3 (&mk_gpio[3])
#define LPC_GPIO4 (&mk_gpio[4])
#define LPC_TIM0 (&mk_tim[0])
#define LPC_TIM1 (&mk_tim[1])
#define LPC_TIM2 (&mk_tim[2])
#define LPC_TIM3 (&mk_tim[3])
#define LPC_SC (&mk_sc)
#define LPC_PINCON (&mk_pincon)
#define LPC_ADC (&mk_adc)
#define LPC_PWM1 (&mk_pwm1)
#define LPC_UART0 (&mk_uart[0])
#define LPC_UART1 (&mk_uart[1])
#define LPC_UART2 (&mk_uart[2])
#define LPC_UART3 (&mk_uart[3])
#define LPC_WDT (&mk_wdt)
#define LPC_GPIOINT (&mk_gpioint)


// ---------- interrupt controller: the host layer calls the handlers itself ----------
enum IRQn_Type { PendSV_IRQn = -2, TIMER0_IRQn = 0, TIMER1_IRQn, TIMER2_IRQn, TIMER3_IRQn, ADC_IRQn, USB_IRQn,
                 UART0_IRQn, UART1_IRQn, UART2_IRQn, UART3_IRQn, EINT3_IRQn, WDT_IRQn, PWM1_IRQn, DMA_IRQn };
typedef IRQn_Type IRQn;
struct MkScb { uint32_t VTOR, ICSR, AIRCR; };
extern MkScb mk_scb;
#define SCB (&mk_scb)
void mk_irq_enable(bool on);
bool mk_irq_enabled();
void mk_irq_pend(IRQn_Type irq);
void mk_nvic_enable(IRQn_Type irq, bool on);
void mk_wait_for_interrupt();
[[noreturn]] void mk_system_reset();
static inline void NVIC_SetPriorityGrouping(uint32_t) {}
static inline void NVIC_SetPriority(IRQn_Type, uint32_t) {}
static inline uint32_t NVIC_GetPriority(IRQn_Type) { return 0; }
static inline void NVIC_EnableIRQ(IRQn_Type i) { mk_nvic_enable(i, true); }
static inline void NVIC_DisableIRQ(IRQn_Type i) { mk_nvic_enable(i, false); }
static inline void NVIC_SetVector(IRQn_Type, uint32_t) {}
static inline void NVIC_SetPendingIRQ(IRQn_Type i) { mk_irq_pend(i); }
static inline void __disable_irq(void) { mk_irq_enable(false); }
static inline void __enable_irq(void) { mk_irq_enable(true); }
static inline void __debugbreak(void) {}
static inline void __WFI(void) { mk_wait_for_interrupt(); }
static inline void __NOP(void) {}
static inline void __DSB(void) {}
static inline void __ISB(void) {}
static inline uint32_t __get_PRIMASK(void) { return mk_irq_enabled() ? 0 : 1; }
static inline void __set_PRIMASK(uint32_t v) { mk_irq_enable(v == 0); }
static inline void __set_BASEPRI(uint32_t) {}
static inline void NVIC_SystemReset(void) { mk_system_reset(); }

static inline int __mriPlatform_CommUartIndex(void) { return 0; }
static inline int __mriPlatform_CommHasReceiveData(void) { return 0; }
extern "C" void __mriPlatform_EnteringDebuggerHook();
extern "C" void __mriPlatform_LeavingDebuggerHook();

// ---------- UART vendor library used by SerialConsole (captures output) ----------
enum FunctionalState { DISABLE = 0, ENABLE = 1 };
enum TRANSFER_BLOCK_Type { NONE_BLOCKING = 0, BLOCKING };
struct UART_CFG_Type { uint32_t Baud_rate; int Databits, Parity, Stopbits; };
struct UART_FIFO_CFG_Type { int FIFO_ResetRxBuf, FIFO_ResetTxBuf, FIFO_DMAMode, FIFO_Level; };
struct PINSEL_CFG_Type { uint8_t Portnum, Pinnum, Funcnum, Pinmode, OpenDrain; };
#define UART_DATABIT_8 0
#define UART_PARITY_NONE 0
#define UART_STOPBIT_1 0
#define UART_FIFO_TRGLEV0 0
#define UART_INTCFG_RBR 0
#define UART_INTCFG_RLS 1
#define UART_INTCFG_THRE 2
#define UART_IIR_INTID_MASK 0xE
#define UART_IIR_INTID_RLS 0x6
#define UART_IIR_INTID_RDA 0x4
#define UART_IIR_INTID_CTI 0xC
#define UART_LSR_OE 1
#define UART_LSR_PE 2
#define UART_LSR_FE 4
#define UART_LSR_BI 8
#define UART_LSR_RXFE 0x80
#define PINSEL_PINMODE_PULLUP 0
#define PINSEL_PINMODE_NORMAL 0
#define PINSEL_PINMODE_TRISTATE 2
static inline void UART_ConfigStructInit(UART_CFG_Type *c) { c->Baud_rate = 9600; }
static inline void UART_FIFOConfigStructInit(UART_FIFO_CFG_Type *) {}
static inline void UART_Init(LPC_UART_TypeDef *, UART_CFG_Type *) {}
static inline void UART_DeInit(LPC_UART_TypeDef *) {}
static inline void UART_FIFOConfig(LPC_UART_TypeDef *, UART_FIFO_CFG_Type *) {}
static inline void UART_TxCmd(LPC_UART_TypeDef *, FunctionalState) {}
static inline void UART_IntConfig(LPC_UART_TypeDef *, int, FunctionalState) {}
static inline void PINSEL_ConfigPin(PINSEL_CFG_Type *) {}
static inline uint32_t UART_GetIntId(LPC_UART_TypeDef *) { return 1; }
static inline uint32_t UART_GetLineStatus(LPC_UART_TypeDef *) { return 0; }
static inline uint32_t UART_Receive(LPC_UART_TypeDef *, uint8_t *, uint32_t, TRANSFER_BLOCK_Type) { return 0; }
static inline uint32_t UART_Send(LPC_UART_TypeDef *, uint8_t *data, uint32_t len, TRANSFER_BLOCK_Type) { return 0; }
static inline void UART_SendByte(LPC_UART_TypeDef *, uint8_t) {}

typedef enum { P0_0 = 0x000, P0_1, P0_2, P0_3, P0_4, P0_5, P0_6, P0_7, P0_8, P0_9, P0_10, P0_11, P0_15 = 0x00F,
               P0_16, P0_17, P0_18, P0_19, P0_20, P0_21, P0_22, P0_23, P0_24, P0_25, P0_26, P0_27, P0_28, P0_29, P0_30,
               P1_0 = 0x020, P1_1, P1_2, P1_3, P1_4, P1_5, P1_6, P1_7, P1_8, P1_9, P1_10, P1_11, P1_12, P1_13, P1_14, P1_15, P1_16, P1_17, P1_18 = 0x032, P1_19, P1_20, P1_21, P1_22, P1_23, P1_24, P1_25, P1_26, P1_27, P1_28, P1_29,
               P2_0 = 0x040, P2_1, P2_2, P2_3, P2_4, P2_5, P2_6, P2_7, P2_8, P2_9, P2_10, P2_11, P2_12, P2_13,
               P3_25 = 0x079, P3_26, P4_28 = 0x09C, P4_29, NC = (int)0xFFFFFFFF } PinName;
typedef enum { Port0 = 0, Port1, Port2, Port3, Port4 } PortName;
static inline PinName port_pin(PortName p, int pin) { return (PinName)((int)p * 32 + pin); }
static inline void FIO_SetDir(int, uint32_t, uint8_t) {}
static inline void FIO_SetValue(int port, uint32_t mask) { mk_gpio[port].FIOSET = mask; }
static inline void FIO_ClearValue(int port, uint32_t mask) { mk_gpio[port].FIOCLR = mask; }
static inline uint32_t FIO_ReadValue(int port) { return mk_gpio[port].FIOPIN; }
typedef int PinMode;
#define PullUp 0
#define PullDown 3
#define PullNone 2
namespace mbed {
// A callback on a virtual timer; SoftPWM uses it.
class Ticker {
public:
    Ticker() = default;
    ~Ticker() { detach(); }
    void attach_us(std::function<void()> f, uint32_t us);
    template <typename O, typename M> void attach_us(O o, M m, uint32_t us) { attach_us([o, m] { (o->*m)(); }, us); }
    template <typename O, typename M> void attach(O o, M m, float s) { attach_us(o, m, (uint32_t)(s * 1e6f)); }
    void detach();
protected:
    bool once_ = false;
    friend struct MkTimers;
};
class Timeout : public Ticker { public: Timeout() { once_ = true; } };
class Timer {
    uint32_t t0_ = 0;
public:
    void start() { t0_ = us_ticker_read(); }
    void stop() {}
    void reset() { t0_ = us_ticker_read(); }
    int read_us() { return us_ticker_read() - t0_; }
    float read() { return read_us() / 1e6f; }
    int read_ms() { return read_us() / 1000; }
};
class PwmOut {
public:
    explicit PwmOut(PinName pin);
    void period(float seconds);
    void period_us(int us) { period(us / 1e6f); }
    void period_ms(int ms) { period(ms / 1e3f); }
    void write(float duty);
    float read() { return duty_; }
    void pulsewidth(float s) { write(period_ > 0 ? s / period_ : 0); }
    void pulsewidth_us(int us) { pulsewidth(us / 1e6f); }
    PwmOut &operator=(float duty) { write(duty); return *this; }
    operator float() { return duty_; }
    PinName pin() const { return pin_; }
    float frequency() const { return period_ > 0 ? 1.0f / period_ : 0; }
private:
    PinName pin_;
    float duty_ = 0, period_ = 0.02f;
};
class InterruptIn {
public:
    explicit InterruptIn(PinName pin);
    ~InterruptIn();
    int read();
    void mode(int) {}
    void rise(void (*f)()) { if (f) rise_ = f; else rise_ = nullptr; }
    void fall(void (*)()) {}
    template <typename O, typename M> void rise(O o, M m) { rise_ = [o, m] { (o->*m)(); }; }
    template <typename O, typename M> void fall(O, M) {}
    void enable_irq() {}
    void disable_irq() {}
    PinName pin() const { return pin_; }
    std::function<void()> rise_;
private:
    PinName pin_;
};
class Serial {
public:
    enum IrqType { RxIrq = 0, TxIrq };
    Serial(PinName tx, PinName rx);
    ~Serial();
    void baud(int) {}
    int putc(int c);
    int getc();
    int readable();
    int writeable() { return 1; }
    void attach(std::function<void()> f, IrqType type = RxIrq) { if (type == RxIrq) rx_ = std::move(f); }
    void attach(std::nullptr_t, IrqType type = RxIrq) { if (type == RxIrq) rx_ = nullptr; }
    template <typename O, typename M> void attach(O *o, M m, IrqType type = RxIrq) { if (type == RxIrq) rx_ = [o, m] { (o->*m)(); }; }
    int port() const { return port_; }
    std::function<void()> rx_;
private:
    int port_;
};
class SPI {
public:
    SPI(PinName, PinName, PinName) {}
    void format(int, int = 0) {}
    void frequency(int) {}
    int write(int) { return 0; }
};
// The only device on the bus is the settings EEPROM (host/makera_hw.cpp).
class I2C {
public:
    I2C(PinName, PinName) {}
    void frequency(int) {}
    void start();
    void stop();
    int write(int byte);
    int read(int ack);
    bool is_timed_out() { return false; }
    enum Acknowledge { NoACK = 0, ACK = 1 };
};
class DigitalOut { public: DigitalOut(PinName) {} void write(int) {} int read() { return 0; } DigitalOut &operator=(int) { return *this; } operator int() { return 0; } };
class DigitalIn { public: DigitalIn(PinName) {} int read() { return 0; } void mode(int) {} operator int() { return 0; } };
class AnalogIn { public: AnalogIn(PinName) {} float read() { return 0; } };
}
using mbed::Ticker; using mbed::Timeout; using mbed::InterruptIn;
static inline void __mk_unused_port_pins() {}
static const PinName p5 = (PinName)5;
static const PinName p6 = (PinName)6;
static const PinName p7 = (PinName)7;
static const PinName p8 = (PinName)8;
static const PinName p9 = (PinName)9;
static const PinName p10 = (PinName)10;
static const PinName p11 = (PinName)11;
static const PinName p12 = (PinName)12;
static const PinName p13 = (PinName)13;
static const PinName p14 = (PinName)14;
static const PinName p15 = (PinName)15;
static const PinName p16 = (PinName)16;
static const PinName p17 = (PinName)17;
static const PinName p18 = (PinName)18;
static const PinName p19 = (PinName)19;
static const PinName p20 = (PinName)20;
static const PinName p21 = (PinName)21;
static const PinName p22 = (PinName)22;
static const PinName p23 = (PinName)23;
static const PinName p24 = (PinName)24;
static const PinName p25 = (PinName)25;
static const PinName p26 = (PinName)26;
static const PinName p27 = (PinName)27;
static const PinName p28 = (PinName)28;
static const PinName p29 = (PinName)29;
static const PinName p30 = (PinName)30;
