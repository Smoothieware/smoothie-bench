//! Module-support policy: the cases of the copied policy plus one enabled case per family.
use bench_config::smoothie::{apply_edits, check_module_policy, ConfigDocument, ModuleFinding};

fn policy(text: &str) -> Vec<ModuleFinding> {
    check_module_policy(&ConfigDocument::parse_str(text))
}

fn modules(text: &str) -> Vec<(String, usize)> {
    policy(text).into_iter().map(|f| (f.module, f.line)).collect()
}

#[test]
fn one_enabled_case_per_family() {
    for (code, text, module) in [
        ("CFG_M001", "[lathe]\nenable = true\nencoder_ppr = 0\n", "lathe"),
        ("CFG_M002", "[els]\nenable = t\n", "els"),
        ("CFG_M003", "[drillingcycles]\nenable = 1\n", "drillingcycles"),
        ("CFG_M004", "[max7219]\nenable = true\n", "max7219"),
        ("CFG_M005", "[st7920]\nenable = true\n", "st7920"),
        ("CFG_M006", "[tm1638]\nenable = true\n", "tm1638"),
        ("CFG_M007", "[mpg]\nx.enable = true\n", "mpg.x"),
        ("CFG_M008", "[dro]\nx.pin = PA1\n", "dro.x"),
        ("CFG_M009", "[button box]\nmain.pin = PA1\n", "button box.main"),
    ] {
        let found = policy(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!((found[0].code, found[0].module.as_str(), found[0].line), (code, module, 2), "{text}");
        let fixed = apply_edits(&ConfigDocument::parse_str(text), &[found[0].fix.clone()]).unwrap();
        assert!(check_module_policy(&ConfigDocument::parse(&fixed)).is_empty(), "fix of {text}");
    }
}

#[test]
fn plain_sections_need_enable_true() {
    for text in ["[lathe]\nenable = false\n", "[lathe]\nenable = yes\n", "[lathe]\nsteps = 3\n", "[els]\n"] {
        assert!(policy(text).is_empty(), "{text}");
    }
}

#[test]
fn mpg_instances_default_off_and_common_counts() {
    assert!(policy("[mpg]\nx.pin = PA1\n").is_empty());
    assert_eq!(modules("[mpg]\ncommon.enable = true\n"), vec![("mpg.common".to_owned(), 2)]);
}

#[test]
fn dro_common_disables_the_family_and_is_skipped() {
    assert!(policy("[dro]\ncommon.enable = false\nx.enable = true\n").is_empty());
    assert_eq!(modules("[dro]\ncommon.enable = true\nx.pin = PA1\n"), vec![("dro.x".to_owned(), 3)]);
    assert!(policy("[dro]\ncommon.enable = true\n").is_empty());
    assert!(policy("[dro]\nx.enable = false\n").is_empty());
    let found = policy("[dro]\nx.pin = PA1\ny.pin = PA2\n");
    assert_eq!(found.len(), 2);
}

#[test]
fn button_box_instances_default_on_and_order_is_sorted() {
    let found = modules("[button box]\nzz.pin = PA1\naa.pin = PA2\nmm.enable = false\n");
    assert_eq!(found, vec![("button box.aa".to_owned(), 3), ("button box.zz".to_owned(), 2)]);
}

#[test]
fn firmware_order_plain_then_sub_sections() {
    let text = "[button box]\nb.pin = PA1\n[lathe]\nenable = true\n[mpg]\nx.enable = true\n";
    let codes: Vec<_> = policy(text).into_iter().map(|f| f.code).collect();
    assert_eq!(codes, vec!["CFG_M007", "CFG_M009"]);
}
