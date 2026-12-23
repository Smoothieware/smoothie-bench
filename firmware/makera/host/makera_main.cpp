// Entry point: arguments, the SD folder, the host connections and the
// firmware's main loop. Arguments match smoothie-bench-fastboard.
#include <algorithm>
#include <arpa/inet.h>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <map>
#include "makera_console.h"
#include <string>
#include <sys/socket.h>
#include <unistd.h>
#include <vector>

#include "makera_bench.h"
#include "makera_fs.h"
#include "makera_host.h"

#include "Kernel.h"

void init();

namespace {
std::vector<int> listeners;
std::map<int, mk::ConsoleClient> clients;
bool paced_by_bench = false;
// Connections wait in the listen queue until the board has booted: the
// factory restart during boot would otherwise drop them.
bool serving = false;
std::string output;

uint64_t wall_us()
{
    timespec t{};
    clock_gettime(CLOCK_MONOTONIC, &t);
    return static_cast<uint64_t>(t.tv_sec) * 1000000 + t.tv_nsec / 1000;
}
int listen_on(int port)
{
    const int fd = ::socket(AF_INET, SOCK_STREAM, 0);
    int on = 1;
    ::setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
    sockaddr_in address{};
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    address.sin_port = htons(static_cast<uint16_t>(port));
    if (::bind(fd, reinterpret_cast<sockaddr*>(&address), sizeof address) != 0 || ::listen(fd, 4) != 0) {
        std::perror("makera: cannot listen");
        std::exit(2);
    }
    return fd;
}
void flush_output()
{
    if (output.empty()) return;
    for (auto& [fd, client] : clients)
        if (client.mode == mk::ConsoleClient::Native) client.output += output;
    static std::string packets;
    packets += output;
    while (true) {
        auto start = packets.find("\x86\x68");
        if (start == std::string::npos) {
            if (!packets.empty()) packets.erase(0, packets.size() - 1);
            break;
        }
        packets.erase(0, start);
        if (packets.size() < 4) break;
        size_t n = (uint8_t(packets[2]) << 8) | uint8_t(packets[3]);
        if (n < 3) { packets.erase(0, 2); continue; }
        if (packets.size() < n + 6) break;
        unsigned type = uint8_t(packets[4]);
        if (type == 0x81 || type == 0x82 || type == 0x90) {
            auto text = std::string_view(packets).substr(5, n - 3);
            for (auto& [fd, client] : clients) client.message(text);
        }
        packets.erase(0, n + 6);
    }
    output.clear();
}
}

namespace mk {
void net_send(uint8_t byte)
{
    output.push_back(static_cast<char>(byte));
    if (output.size() >= 4096) flush_output();
}
void net_poll(int timeout_ms)
{
    flush_output();
    std::vector<pollfd> entries;
    for (const int fd : listeners) entries.push_back({serving ? fd : -1, POLLIN, 0});
    for (const auto& [fd, client] : clients)
        entries.push_back({fd, short(POLLIN | (client.output.empty() ? 0 : POLLOUT)), 0});
    if (::poll(entries.data(), entries.size(), timeout_ms) > 0) {
        for (size_t i = 0; i < entries.size(); ++i) {
            if (!(entries[i].revents & (POLLIN | POLLHUP | POLLERR | POLLOUT))) continue;
            if (i < listeners.size()) {
                const int client = ::accept(entries[i].fd, nullptr, nullptr);
                if (client >= 0) { fcntl(client, F_SETFD, FD_CLOEXEC); if (clients.size() < 32) clients.try_emplace(client); else ::close(client); }
                continue;
            }
            const int fd = entries[i].fd;
            auto& client = clients.at(fd);
            bool ok = !(entries[i].revents & (POLLHUP | POLLERR));
            if (entries[i].revents & POLLIN) {
                char buffer[4096];
                auto count = ::recv(fd, buffer, sizeof buffer, MSG_DONTWAIT);
                ok = count > 0 && client.receive({buffer, size_t(count)});
            }
            if (ok && !client.output.empty()) {
                auto count = ::send(fd, client.output.data(), client.output.size(), MSG_DONTWAIT | MSG_NOSIGNAL);
                if (count > 0) client.output.erase(0, size_t(count));
                else if (errno != EAGAIN && errno != EINTR) ok = false;
            }
            if (!ok || client.output.size() > 262144 ||
                (client.mode == ConsoleClient::Closing && client.output.empty())) {
                ::close(fd);
                clients.erase(fd);
            }
        }
    }
    serial_interrupts();
}
}

namespace {
int factory = 0;
}
namespace mk {
int factory_model() { return factory; }
}

int main(int argc, char** argv)
{
    std::signal(SIGPIPE, SIG_IGN);
    std::setvbuf(stdout, nullptr, _IOLBF, 0);
    std::string sd;
    int bench = -1;
    uint32_t generation = 0;
    bool version = false;
    int model = 0;
    for (int i = 1; i < argc; ++i) {
        const std::string argument = argv[i];
        const auto value = [&](const char* prefix) -> const char* {
            const size_t length = std::strlen(prefix);
            return argument.compare(0, length, prefix) == 0 ? argv[i] + length : nullptr;
        };
        if (const char* v = value("--sd=")) sd = v;
        else if (const char* v2 = value("--sd-fd=")) sd = "/proc/self/fd/" + std::string(v2);
        else if (const char* v3 = value("--listen-fd=")) listeners.push_back(std::atoi(v3));
        else if (const char* v4 = value("--listen=")) listeners.push_back(listen_on(std::atoi(v4)));
        else if (const char* v5 = value("--bench-fd=")) bench = std::atoi(v5);
        else if (argument == "--bench-pace") paced_by_bench = true;
        else if (const char* v6 = value("--bench-generation=")) generation = static_cast<uint32_t>(std::strtoul(v6, nullptr, 10));
        else if (const char* v7 = value("--model=")) model = std::atoi(v7);
        else if (argument == "--version") version = true;
        else { std::fprintf(stderr, "makera: unknown argument %s\n", argument.c_str()); return 2; }
    }
    if (version) {
        std::printf("smoothie-bench makera %s %s\n", MK_FAMILY, __GITVERSIONSTRING__);
        return 0;
    }
    if (sd.empty()) {
        std::fprintf(stderr, "makera: --sd=DIR or --sd-fd=N is required\n");
        return 2;
    }
    mk::set_arguments(argv);
    factory = model;
    mk::set_sd_root(sd);
    mk::set_eeprom_file(sd + "/.makera-eeprom.bin");
    mk::bench_configure(bench, paced_by_bench, generation);
    // A new board gets what the factory puts on its card: the model, which the
    // firmware stores in its EEPROM (restarting itself), and the settings file.
    // The marker keeps it to once: the firmware stores nothing when the values
    // equal its defaults, and it restarts after reading the file either way.
    const std::string marker = sd + "/.makera-factory";
    if (model && ::access(marker.c_str(), F_OK) != 0) {
        if (FILE* done = std::fopen(marker.c_str(), "w")) std::fclose(done);
        if (FILE* file = std::fopen((sd + "/factory.ini").c_str(), "w")) {
            std::fprintf(file, "Machine_Model %d\nA_Axis_home_enable 1\nC_Axis_home_enable 1\nAtc_enable %d\nCE1_Expand 0\n", model, model == 1);
            std::fclose(file);
        }
    }
    if (::access((sd + "/config.ini").c_str(), F_OK) != 0 && ::access((sd + "/config.txt").c_str(), F_OK) != 0 && ::access((sd + "/config").c_str(), F_OK) != 0) {
        if (FILE* file = std::fopen((sd + "/config.txt").c_str(), "w")) {
            std::fputs("sd_ok true\n", file);
            std::fclose(file);
        }
    }

    init();
    mk::periph_start();
    mk::bench_start(__GITVERSIONSTRING__);
    serving = true;

    uint64_t wall_start = wall_us();
    const uint64_t board_start = mk::now_us();
    while (true) {
        THEKERNEL->call_event(ON_MAIN_LOOP);
        THEKERNEL->call_event(ON_IDLE);
        mk::advance(100);
        // Without a bench clock the board runs no faster than real time.
        if (!paced_by_bench) {
            const int64_t ahead = static_cast<int64_t>(mk::now_us() - board_start) - static_cast<int64_t>(wall_us() - wall_start);
            // A firmware delay jumps the board's clock; never sleep it off in one
            // long stall that would leave the console unanswered.
            if (ahead > 20000) wall_start -= static_cast<uint64_t>(ahead - 20000);
            if (ahead > 2000) mk::net_poll(static_cast<int>(std::min<int64_t>(ahead, 20000) / 1000));
        }
    }
}
