// Option parsing of v2_bench_stream.cpp (split to stay under 600 lines).
namespace {
// Returns 0 or an errno value; unknown "--bench-*" options are rejected.
int parse_options()
{
    int counted = 0;
    for (int i = 0; i < v2_host_extra_option_count(); ++i) {
        const std::string option = v2_host_extra_option(i);
        if (option.rfind("--bench-demo-", 0) == 0) continue;   // read by the SD volume (the /demo folder)
        ++counted;
        if (option.rfind("--bench-fd=", 0) == 0) {
            const auto value = option.substr(11);
            int descriptor = -1;
            auto parsed = std::from_chars(value.data(), value.data() + value.size(), descriptor);
            if (value.empty() || parsed.ec != std::errc{} || parsed.ptr != value.data() + value.size() || descriptor < 3 ||
                options.descriptor >= 0) return EINVAL;
            if (const int error = v2_network_report_validate(descriptor)) return error;
            options.descriptor = descriptor;
        } else if (option.rfind("--bench-format=", 0) == 0) {
            const auto value = option.substr(15);
            if (value != "steps" && value != "positions") return EINVAL;
            options.bench = true;
            options.positions = value == "positions";
        } else if (option == "--bench-log") {
            options.log = true;
        } else if (option.rfind("--bench-generation=", 0) == 0) {
            const auto value = option.substr(19);
            auto parsed = std::from_chars(value.data(), value.data() + value.size(), options.generation);
            if (value.empty() || parsed.ec != std::errc{} || parsed.ptr != value.data() + value.size()) return EINVAL;
        } else if (option == "--bench-pace") {
            options.pace = true;
        } else return EINVAL;
    }
    if (options.descriptor < 0 && counted > 0) return EINVAL;   // format/log need a channel
    return 0;
}
}
