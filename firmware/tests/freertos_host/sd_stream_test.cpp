#include "v2_sd_stream.h"
#include <string>
extern "C" int v2_cpp_stream_test()
{
    V2SdFileStream output("/jobs/fat/cpp-stream", std::ios::out | std::ios::trunc);
    if (!output.is_open()) return 1;
    output << "one\ntwo\n";
    output.close();
    if (output.fail()) return 2;
    V2SdFileStream input;
    input.open("/jobs/fat/cpp-stream", std::ios::in);
    std::string line;
    if (!input.is_open() || !std::getline(input, line) || line != "one" ||
        !std::getline(input, line) || line != "two") return 3;
    input.close();
    V2SdFileStream missing("/jobs/fat/missing-cpp", std::ios::in);
    if (missing.is_open() || !missing.fail()) return 4;
    V2SdFileStream append("/jobs/fat/cpp-stream", std::ios::out | std::ios::app);
    if (!append.is_open()) return 5;
    append << "three\n";
    append.close();
    if (append.fail()) return 6;
    input.open("/jobs/fat/cpp-stream", std::ios::in | std::ios::ate);
    if (!input.is_open() || input.tellg() != std::streampos(14)) return 7;
    input.seekg(0);
    if (!std::getline(input, line) || line != "one" ||
        !std::getline(input, line) || line != "two" ||
        !std::getline(input, line) || line != "three") return 8;
    input.close();
    V2SdFileStream invalid("/jobs/fat/cpp-stream", std::ios::app | std::ios::trunc);
    return invalid.is_open() || !invalid.fail() ? 9 : 0;
}
