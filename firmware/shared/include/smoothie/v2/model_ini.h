// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once
#include <istream>
#include <map>
#include <set>
#include <string>
namespace smoothie { namespace v2 {
// Bounded strict synthetic INI syntax; failure leaves sections empty.
bool read_model_ini(std::istream&, const std::set<std::string>& allowed,
                    std::map<std::string,std::string>& sections);
} }
