// C ABI over the firmware's own arm solutions (plan 03 step 3.4).
#include "ConfigReader.h"
#include "CartesianSolution.h"
#include "CoreXZSolution.h"
#include "HBotSolution.h"
#include "LinearDeltaSolution.h"
#include "MorganSCARASolution.h"
#include "RotaryDeltaSolution.h"

extern "C" void* parity_new(int which, const char* const* keys, const double* values, size_t count) {
    ConfigReader reader;
    for (size_t i = 0; i < count; i++) reader.values[keys[i]] = values[i];
    switch (which) {
        case 0: return static_cast<BaseSolution*>(new CartesianSolution(reader));
        case 1: return static_cast<BaseSolution*>(new HBotSolution(reader));
        case 2: return static_cast<BaseSolution*>(new CoreXZSolution(reader));
        case 3: return static_cast<BaseSolution*>(new LinearDeltaSolution(reader));
        case 4: return static_cast<BaseSolution*>(new RotaryDeltaSolution(reader));
        default: return static_cast<BaseSolution*>(new MorganSCARASolution(reader));
    }
}

extern "C" void parity_free(void* solution) { delete static_cast<BaseSolution*>(solution); }

extern "C" void parity_inverse(const void* solution, const float* axes, float* actuators) {
    ActuatorCoordinates out{};
    static_cast<const BaseSolution*>(solution)->cartesian_to_actuator(axes, out);
    for (size_t i = 0; i < 3; i++) actuators[i] = out[i];
}

extern "C" void parity_forward(const void* solution, const float* actuators, float* axes) {
    ActuatorCoordinates in{};
    for (size_t i = 0; i < 3; i++) in[i] = actuators[i];
    static_cast<const BaseSolution*>(solution)->actuator_to_cartesian(in, axes);
}
