CXX ?= g++

all:
	mkdir -p output
	$(CXX) -std=c++17 -Wall -Wextra -Werror -Isrc/storage tests/sd_open_test.cpp src/storage/sd_open.cpp src/storage/v2_fatfs_paths.cpp -o output/sd-open-test
	output/sd-open-test
