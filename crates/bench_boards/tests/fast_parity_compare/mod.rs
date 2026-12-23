//! How two replies to the same line are compared: run-to-run noise is masked (`normalise`), and an `M303`
//! autotune, which depends on the firmware's loop timing, is compared within a tolerance (`autotune_close`).

/// Text that differs between two runs of the same board: free memory, the clock, the build.
pub(super) fn normalise(line: &str, reply: &str) -> String {
    let volatile = |l: &str| {
        (line == "mem" && !l.trim().is_empty())
            || (line == "date")
            || l.starts_with("Build version")
            || l.contains("FIRMWARE_VERSION_URL")
            || l.starts_with("Build date")
            // Raw pulse totals since boot include each homing overshoot past the endstop, which depends on where
            // the 10 ms endstop poll falls relative to the move (two fast runs of G28 alone differed by one step).
            || (line == "get pos" && l.starts_with("RAW:"))
    };
    // `net -n`: the NAT's remote ports and the sockets' keep-alive ages and timeouts change from run to run.
    let socket = |l: &str| -> String {
        if !(line.starts_with("net") && l.starts_with("TCP ")) {
            return l.trim_end().to_owned();
        }
        // `ip:%5d` is one word for a five-digit port and two for a short one: drop the number before splitting.
        let l = match l.find("ip:") {
            Some(i) => {
                let rest = l[i + 3..].trim_start();
                format!("{}ip: {}", &l[..i], rest.trim_start_matches(|c: char| c.is_ascii_digit()))
            }
            None => l.to_owned(),
        };
        let words: Vec<&str> = l.split_whitespace().collect();
        let state = words.iter().position(|w| w.starts_with('e')).unwrap_or(words.len());
        words
            .iter()
            .enumerate()
            .map(|(i, w)| if w.starts_with("ip:") || i == state + 1 || i == state + 2 { "*" } else { w })
            .collect::<Vec<_>>()
            .join(" ")
    };
    // `M105`: the fast board spends each time grant at once and the firmware at most in real time, so right after a
    // set point one may have run a PID tick more than the other. Current readings and heater power are masked; the
    // heat-up itself is compared over time by the FDM benchmark (documentation/fast-mode.md).
    let temperatures = |l: String| -> String {
        if line != "M105" {
            return l;
        }
        l.split(' ')
            .map(|w| match w.split_once(':') {
                Some((d, _)) if !d.is_empty() && d.chars().all(|c| c.is_ascii_uppercase()) => {
                    format!("{d}:*")
                }
                _ if w.starts_with('@') => "@*".to_owned(),
                _ => w.to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    reply.lines().filter(|l| !volatile(l)).map(socket).map(temperatures).collect::<Vec<_>>().join("\n")
}

/// `M303` autotune runs and `M301` after them. Observed: the firmware's results change from run to run (hot end Ku
/// 511.8 to 556.9 over four runs) while the fast board's do not (hot end Ku 573.840088 every time); its loop is
/// `safe_sleep(50)` = five `vTaskDelay(10)`, likely waking late on the loaded host, which shifts its status lines,
/// cycle count and oscillation period. The lines that depend on that timing are dropped; the rest must match word
/// for word, numbers within 20 % (the tuned factors of the two boards were 0 to 14.3 % apart over those runs).
pub(super) fn autotune_close(exact: &str, fast: &str) -> bool {
    let timing = |l: &&str| {
        !(l.starts_with("// Autopid Status")
            || l.starts_with("// Cycle")
            || l.starts_with("WARNING: Autopid did not resolve")
            || l.trim_start().starts_with("Ku:"))
    };
    let words = |text: &str| -> Vec<String> {
        text.lines()
            .filter(timing)
            .flat_map(|l| l.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
            .collect()
    };
    let (e, f) = (words(exact), words(fast));
    e.len() == f.len()
        && e.iter().zip(&f).all(|(a, b)| {
            let number = |w: &str| w.rsplit(':').next().and_then(|n| n.parse::<f64>().ok());
            match (number(a), number(b)) {
                (Some(x), Some(y))
                    if a.trim_end_matches(|c: char| c != ':') == b.trim_end_matches(|c: char| c != ':') =>
                {
                    (x - y).abs() <= 0.2 * x.abs().max(y.abs())
                }
                _ => a == b,
            }
        })
}
