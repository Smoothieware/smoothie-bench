// Appended inside namespace ecce. The subprocess has only the two pre-opened
// documents and a duplex console on descriptor 2. No user paths cross the ABI.
int _inbyte();
} // namespace ecce
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>
#include <cerrno>

int ecce::_inbyte() {
    char c = 0;
    ssize_t n;
    do { n = ::read(2, &c, 1); } while (n < 0 && errno == EINTR);
    return n == 1 && c != 3 ? c : 0;
}

static const char* document(int fd, const char* path) {
    struct stat status{};
    return fstat(fd, &status) == 0 && S_ISREG(status.st_mode) ? path : "";
}

extern "C" int run_file_editor() {
    struct stat channel{};
    if (fstat(2, &channel) || !S_ISSOCK(channel.st_mode)) return 1;
    return ecce::main(document(0, "/proc/self/fd/0"), document(1, "/proc/self/fd/1"),
        [](char c) {
            ssize_t n;
            do { n = ::send(2, &c, 1, MSG_NOSIGNAL); } while (n < 0 && errno == EINTR);
            if (n != 1) _exit(1);
        });
}
