// Stand-in for the firmware's Module: nothing is ever homed or halted.
#pragma once

class Module {
    public:
        static Module* lookup(const char*) { return nullptr; }
        static void broadcast_halt(bool) {}
        static bool is_halted() { return false; }
        bool request(const char*, void*) { return false; }
};
