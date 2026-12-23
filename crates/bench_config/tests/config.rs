//! AB-11/12 tests, ported to the step-3.2b `smoothie` API.
use bench_config::first_boot::{first_boot, Template};
use bench_config::ini_io::{read_ini, write_ini_atomic, MAX_INI_BYTES};
use bench_config::simulation_ini::validate_simulation_ini;
use bench_config::smoothie::{apply_edits, check_module_policy, ConfigDocument, ConfigEdit, ModuleFinding};
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sb-cfg-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn policy(text: &str) -> Vec<ModuleFinding> {
    check_module_policy(&ConfigDocument::parse_str(text))
}

#[test]
fn one_config_per_family_is_rejected_with_line() {
    for (text, module, line) in [
        ("[lathe]\nenable = true\nencoder_ppr = 0\n", "lathe", 2),
        ("[els]\nenable = true\n", "els", 2),
        ("[drillingcycles]\nenable = true\n", "drillingcycles", 2),
        ("[max7219]\nenable = true\n", "max7219", 2),
        ("[st7920]\nenable = true\n", "st7920", 2),
        ("[tm1638]\nenable = true\n", "tm1638", 2),
        ("[mpg]\nx.enable = true\n", "mpg.x", 2),
        ("[dro]\nx.enable = true\n", "dro.x", 2),
        ("[button box]\nmain.enable = true\n", "button box.main", 2),
    ] {
        let found = policy(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!((found[0].module.as_str(), found[0].line), (module, line));
    }
}

#[test]
fn accepted_configs() {
    assert!(policy("[lathe]\nenable = false\n").is_empty());
    assert!(policy("[dro]\ncommon.enable = false\nx.enable = true\n").is_empty());
    assert!(policy("[mpg]\nx.pin = PA1\n").is_empty());
    assert!(policy("").is_empty());
}

#[test]
fn templates_round_trip_and_are_supported() {
    for t in [Template::Minimal, Template::Printer3d, Template::Cnc, Template::Delta] {
        let text = t.text();
        assert_eq!(ConfigDocument::parse_str(text).to_bytes(), text.as_bytes());
        assert!(policy(text).is_empty());
    }
}

#[test]
fn edit_one_key_changes_one_line() {
    let text = Template::Printer3d.text();
    let document = ConfigDocument::parse_str(text);
    let edit =
        ConfigEdit::SetKey { section: "network".into(), key: "enable".into(), value: "changed_value".into() };
    let new = String::from_utf8(apply_edits(&document, &[edit]).unwrap()).unwrap();
    let changed = text.lines().zip(new.lines()).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 1);
    assert_eq!(text.lines().count(), new.lines().count());
    let missing = ConfigEdit::CommentOutKey { section: "network".into(), key: "no_such_key".into() };
    assert!(apply_edits(&document, &[missing]).is_err());
}

#[test]
fn big_file_refused_and_writes_are_atomic() {
    let dir = scratch("io");
    let path = dir.join("config.ini");
    std::fs::write(&path, vec![b'#'; MAX_INI_BYTES as usize + 1024]).unwrap();
    assert!(read_ini(&path).is_err());
    let (a, b) = ("a=1\n".repeat(5000), "b=2\n".repeat(7000));
    let handles: Vec<_> = [a.clone(), b.clone()]
        .into_iter()
        .map(|text| {
            let p = path.clone();
            std::thread::spawn(move || write_ini_atomic(&p, &text).unwrap())
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let got = std::fs::read_to_string(&path).unwrap();
    assert!(got == a || got == b);
    assert!(write_ini_atomic(&path, &"x".repeat(MAX_INI_BYTES as usize + 1)).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn simulation_ini_rules() {
    assert!(validate_simulation_ini("[thermal]\nhotend.enable = true\n").is_ok());
    for bad in ["[axis]\nx = 1\n", "[switch]\n", "[probe]\n"] {
        assert!(validate_simulation_ini(bad)
            .unwrap_err()
            .contains("mechanical model sections are not supported (spec 13.6)"));
    }
}

#[test]
fn first_boot_never_overwrites() {
    let dir = scratch("fb");
    assert_eq!(first_boot(&dir, Template::Minimal).unwrap(), ["config.ini"]);
    assert!(!dir.join("simulation.ini").exists());
    let written = std::fs::read_to_string(dir.join("config.ini")).unwrap();
    assert!(policy(&written).is_empty(), "first-boot config enables an unsupported module");
    std::fs::write(dir.join("config.ini"), "custom\n").unwrap();
    assert!(first_boot(&dir, Template::Cnc).unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(dir.join("config.ini")).unwrap(), "custom\n");
    let _ = std::fs::remove_dir_all(&dir);
}
