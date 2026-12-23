use super::*;

fn p(line: &str) -> Vec<Gcode> {
    GcodeProcessor::new().parse(line).expect("parses")
}

fn args(g: &Gcode) -> Vec<(char, f32)> {
    g.args.to_vec()
}

fn with_checksum(body: &str) -> String {
    let cs = body.bytes().fold(0_u8, |a, c| a ^ c);
    format!("{body}*{cs}")
}

#[test]
fn simple_move() {
    let g = p("G1 X10 Y-2.5 F3000");
    assert_eq!(g.len(), 1);
    assert_eq!((g[0].letter, g[0].code, g[0].subcode), (CommandLetter::G, 1, 0));
    assert_eq!(args(&g[0]), vec![('X', 10.0), ('Y', -2.5), ('F', 3000.0)]);
    assert_eq!(g[0].name(), "G1");
}

#[test]
fn multiple_codes_per_line() {
    let g = p("G91 G1 X1 M3 S100");
    let names: Vec<String> = g.iter().map(Gcode::name).collect();
    assert_eq!(names, ["G91", "G1", "M3"]);
    assert_eq!(args(&g[1]), vec![('X', 1.0)]);
    assert_eq!(args(&g[2]), vec![('S', 100.0)]);
}

#[test]
fn bare_axis_words_use_the_modal_motion() {
    let mut gp = GcodeProcessor::new();
    assert_eq!(gp.modal_motion(), 0);
    let g = gp.parse("X10 Y5").unwrap();
    assert_eq!((g[0].code, args(&g[0])), (0, vec![('X', 10.0), ('Y', 5.0)]));
    gp.parse("G1 X1").unwrap();
    assert_eq!(gp.modal_motion(), 1);
    let g = gp.parse("X10").unwrap();
    assert_eq!((g[0].letter, g[0].code, g[0].subcode), (CommandLetter::G, 1, 0));
    gp.parse("G3").unwrap();
    assert_eq!(gp.modal_motion(), 3);
    gp.parse("G38.2 Z-5").unwrap();
    assert_eq!(gp.modal_motion(), 3, "G38 is not group 1 motion 0..3");
    gp.parse("G2.5").unwrap();
    assert_eq!(gp.parse("X1").unwrap()[0].name(), "G2.5");
}

#[test]
fn comments_and_blank_lines() {
    assert!(p("").is_empty());
    assert!(p("   ").is_empty());
    assert!(p("; hello G1 X1").is_empty());
    assert!(p("(only a comment)").is_empty());
    let g = p("G1 (move) X5 ; trailing");
    assert_eq!(args(&g[0]), vec![('X', 5.0)]);
    let g = p("G1 (unterminated X5");
    assert!(g[0].args.is_empty());
}

#[test]
fn probe_code_with_subcode_and_t_code() {
    let g = p("G38.2 Z-10 F50");
    assert_eq!((g[0].code, g[0].subcode, g[0].name()), (38, 2, "G38.2".to_owned()));
    let t = p("T1");
    assert_eq!((t[0].letter, t[0].code, args(&t[0])), (CommandLetter::M, 6, vec![('T', 1.0)]));
    // Only the bare word sets the firmware's `has_t()`: `M6 T1` carries T as a plain argument.
    assert!(t[0].tool_word);
    let m6 = p("M6 T1");
    assert_eq!((m6[0].code, args(&m6[0]), m6[0].tool_word), (6, vec![('T', 1.0)], false));
    let m = p("M114.1");
    assert_eq!((m[0].code, m[0].subcode), (114, 1));
}

#[test]
fn lowercase_and_spaces() {
    let g = p("  g1   x1.5\ty2 ");
    assert_eq!(g[0].name(), "G1");
    assert_eq!(args(&g[0]), vec![('X', 1.5), ('Y', 2.0)]);
    assert_eq!(p("G1 X.5")[0].arg('X'), Some(0.5));
    assert_eq!(p("G1 X-.5")[0].arg('X'), Some(-0.5));
    assert!(p("G1 X1 X2")[0].args.len() == 1 && p("G1 X1 X2")[0].arg('X') == Some(2.0));
}

#[test]
fn garbage_gives_warnings_and_keeps_earlier_codes() {
    let mut gp = GcodeProcessor::new();
    let out = gp.parse_full("G1 X1 G1 Y");
    assert_eq!(out.gcodes.len(), 1);
    assert_eq!(out.gcodes[0].arg('X'), Some(1.0));
    assert_eq!(
        out.error.unwrap().message,
        "// WARNING gcode parse failed Illegal parameter word - G1 X1 G1 Y"
    );
    assert!(!out.resend);
    let e = gp.parse("G X1").unwrap_err();
    assert_eq!(e.message, "// WARNING gcode parse failed Illegal command word - G X1");
    assert!(!e.halts);
    let e = gp.parse("G1 X+1").unwrap_err();
    assert_eq!(e.message, "// WARNING gcode parse failed Illegal parameter word - G1 X+1");
    let e = gp.parse("G1 #5").unwrap_err();
    assert_eq!(e.message, "// WARNING gcode parse failed Illegal word - G1 #5");
    gp.set_grbl_mode(true);
    let e = gp.parse("LS").unwrap_err();
    assert_eq!(e.message, "error:gcode parse failed Illegal parameter word - LS");
    let e = gp.parse("~").unwrap_err();
    assert_eq!(e.message, "error:gcode parse failed Illegal word - ~");
}

#[test]
fn line_numbers_and_checksums() {
    let mut gp = GcodeProcessor::new();
    // first line is 0; N-less lines count
    assert_eq!(gp.parse("G1 X1").unwrap().len(), 1);
    assert_eq!(gp.next_line_number(), 1);
    // a valid numbered line
    let good = with_checksum("N1 G1 X2");
    assert_eq!(gp.parse(&good).unwrap()[0].arg('X'), Some(2.0));
    // wrong checksum: resend of the next number, state unchanged
    let bad = gp.parse_full("N2 G1 X2*1");
    assert!(bad.resend);
    assert_eq!(bad.error.unwrap().message, "rs N2");
    assert_eq!(gp.next_line_number(), 2);
    // wrong number with right checksum
    let wrong = with_checksum("N5 G1 X2");
    assert_eq!(gp.parse(&wrong).unwrap_err().message, "rs N2");
    // no `*`: the checksum is taken as 0, so the line passes only when the XOR of its bytes is 0 (a firmware quirk)
    assert_eq!(gp.parse("N2 G1 X3").unwrap_err().message, "rs N2");
}

#[test]
fn m110_resets_the_counter() {
    let mut gp = GcodeProcessor::new();
    assert!(gp.parse("N0 M110").unwrap().is_empty());
    assert_eq!(gp.next_line_number(), 1);
    assert!(gp.parse("N41 M110*5").unwrap().is_empty());
    assert_eq!(gp.next_line_number(), 42);
    let g = gp.parse(&with_checksum("N42 G1 X1")).unwrap();
    assert_eq!(g.len(), 1);
    // M110 followed by a digit is not M110
    assert!(gp.parse("N7 M1100").is_err());
}

#[test]
fn star_at_end_is_not_a_checksum() {
    let mut gp = GcodeProcessor::new();
    let e = gp.parse_full("N0 G1 X1*");
    // checksum 0 expected, xor of the whole line is not 0 -> resend
    assert!(e.resend || e.error.is_some());
}

#[test]
fn special_line_rewrites() {
    assert_eq!(rewrite_special("M23 a.gcode").as_deref(), Some("m23 a.gcode"));
    assert_eq!(rewrite_special("M32 a.gcode").as_deref(), Some("m32 a.gcode"));
    assert_eq!(rewrite_special("M117 hi").as_deref(), Some("m117 hi"));
    assert_eq!(rewrite_special("M30 /sd/x.g").as_deref(), Some("rm /sd/x.g"));
    assert_eq!(rewrite_special("M23"), None);
    assert_eq!(rewrite_special("m23 x"), None);
    assert_eq!(m28_filename("M28 /sd/a.g"), Some("/sd/a.g"));
    assert_eq!(m28_filename("M28"), None);
    assert!(is_gcode_line("G1 X1") && is_gcode_line("") && is_gcode_line(" ls") && is_gcode_line("LS"));
    assert!(!is_gcode_line("ls") && !is_gcode_line("$G") && !is_gcode_line("g1 x1"));
}
