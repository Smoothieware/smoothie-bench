//! Reader: round trip property (random bytes and mutated samples) and the fixed fixtures.
use super::support::{cases, Rng, SAMPLES};
use bench_config::smoothie::reader::{CFG_P001, CFG_P003, CFG_P007, CFG_P008};
use bench_config::smoothie::{apply_edits, ConfigDocument, LineEnding};

const ALPHABET: &[u8] = b"[]=#. \t\r\nabcdeklnpstxyz019_!^";

fn random_bytes(rng: &mut Rng) -> Vec<u8> {
    let len = rng.below(400) as usize;
    (0..len).map(|_| if rng.below(8) == 0 { rng.below(256) as u8 } else { *rng.pick(ALPHABET) }).collect()
}

fn mutated_sample(rng: &mut Rng) -> Vec<u8> {
    let (_, sample) = *rng.pick(&SAMPLES);
    let mut bytes = sample.to_vec();
    for _ in 0..=rng.below(20) {
        let at = rng.below(bytes.len() as u64 + 1) as usize;
        match rng.below(3) {
            0 => bytes.insert(at, if rng.flip() { *rng.pick(ALPHABET) } else { rng.below(256) as u8 }),
            1 if at < bytes.len() => {
                bytes.remove(at);
            }
            _ if at < bytes.len() => bytes[at] = *rng.pick(ALPHABET),
            _ => {}
        }
    }
    bytes
}

fn round_trip(count: u64, seed: u64) {
    let mut rng = Rng::new(seed);
    for case in 0..count {
        let bytes = if case % 2 == 0 { random_bytes(&mut rng) } else { mutated_sample(&mut rng) };
        let document = ConfigDocument::parse(&bytes);
        assert_eq!(document.to_bytes(), bytes, "case {case}: parse -> serialise must be the identity");
        assert_eq!(apply_edits(&document, &[]).unwrap(), bytes, "case {case}: no edits must change nothing");
    }
}

#[test]
fn round_trip_property_routine() {
    round_trip(cases(256), 0x032b);
}

/// One million cases on demand: `cargo test -p bench_config --test smoothie -- --ignored`.
#[test]
#[ignore = "one million cases; run on demand"]
fn round_trip_property_million() {
    round_trip(1_000_000, 0x032b_0001);
}

#[test]
fn samples_round_trip() {
    for (name, bytes) in SAMPLES {
        assert_eq!(ConfigDocument::parse(bytes).to_bytes(), bytes, "{name}");
    }
}

#[test]
fn duplicate_key_last_wins() {
    let document = ConfigDocument::parse_str("[general]\ngrbl_mode = false\ngrbl_mode = true\n");
    assert_eq!(document.value("general", "grbl_mode").unwrap().value, "true");
    assert_eq!(document.value("general", "grbl_mode").unwrap().line, 3);
    assert_eq!(document.diagnostics_with(CFG_P003).count(), 1);
}

#[test]
fn duplicate_section_first_block_wins() {
    let text = "[general]\ngrbl_mode = true\n\n[network]\nenable = true\n\n[general]\ngrbl_mode = false\n";
    let document = ConfigDocument::parse_str(text);
    assert_eq!(document.value("general", "grbl_mode").unwrap().value, "true");
    let shadowed: Vec<_> = document.diagnostics_with(CFG_P008).map(|d| d.line).collect();
    assert_eq!(shadowed, vec![7]);
}

#[test]
fn adjacent_same_name_blocks_merge() {
    let document = ConfigDocument::parse_str("[switch]\nfan.enable = true\n[switch]\nfan.output_pin = PE1\n");
    let fan = &document.sub_sections("switch")["fan"];
    assert_eq!(fan["output_pin"].value, "PE1");
    assert_eq!(document.diagnostics_with(CFG_P008).count(), 0);
}

#[test]
fn inline_comment_is_stripped() {
    let document = ConfigDocument::parse_str("[general]\ngrbl_mode = true   # yes\n# grbl_mode = false\n");
    assert_eq!(document.value("general", "grbl_mode").unwrap().value, "true");
}

#[test]
fn crlf_round_trips_and_parses() {
    let text = "[general]\r\ngrbl_mode = true\r\n";
    let document = ConfigDocument::parse_str(text);
    assert_eq!(document.line_ending, LineEnding::CrLf);
    assert_eq!(document.value("general", "grbl_mode").unwrap().value, "true");
    assert_eq!(document.to_bytes(), text.as_bytes());
    let edit = bench_config::smoothie::ConfigEdit::AppendEntries {
        section: "general".into(),
        entries: vec![("config-override".into(), "false".into())],
    };
    let written = String::from_utf8(apply_edits(&document, &[edit]).unwrap()).unwrap();
    assert_eq!(written, "[general]\r\ngrbl_mode = true\r\nconfig-override = false\r\n");
}

#[test]
fn invalid_utf8_is_kept_and_reported() {
    let bytes = b"[general]\ngrbl_mode = tr\xffue\nconfig-override = true\n".to_vec();
    let document = ConfigDocument::parse(&bytes);
    assert_eq!(document.to_bytes(), bytes);
    assert_eq!(document.diagnostics_with(CFG_P001).map(|d| d.line).collect::<Vec<_>>(), vec![2]);
    assert_eq!(document.value("general", "config-override").unwrap().value, "true");
}

#[test]
fn reader_semantics_details() {
    let text = "[motion control]\nab\narm_solution=corexy\n[zprobe\nenable = t\n";
    let document = ConfigDocument::parse_str(text);
    assert_eq!(document.value("motion control", "arm_solution").unwrap().value, "corexy");
    assert_eq!(document.diagnostics_with(CFG_P007).count(), 1);
    assert!(bench_config::smoothie::firmware_bool("t"));
    assert!(!bench_config::smoothie::firmware_bool("yes"));
}

#[test]
fn p002_p005_and_p006_name_their_line() {
    let document = bench_config::smoothie::ConfigDocument::parse_str(
        "[General]\nx = 1\n[laser]\nEnable = true\npwm_pin = 2.5\n[nonsense]\ny = 1\n",
    );
    let lines = |code: &'static str| document.diagnostics_with(code).map(|d| d.line).collect::<Vec<_>>();
    // A case-only match of a section and of a key.
    assert_eq!(lines("CFG_P002"), vec![1, 4]);
    // A V1 pin name is not V2 syntax.
    assert_eq!(lines("CFG_P005"), vec![5]);
    // An unknown section is kept and reported.
    assert_eq!(lines("CFG_P006"), vec![6]);
}
