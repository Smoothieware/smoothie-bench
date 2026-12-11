//! SmoothieV2 pin syntax (spec 08 8.3.1) and `PinRef` text form.
use bench_config::definition::PinRef;
use bench_config::pin_syntax::{PinSignal, Pull, SmoothiePin};
use bench_types::BoardId;

#[test]
fn accepted_pin_names() {
    let table: &[(&str, &str)] = &[
        ("PD0", "PD0"),
        ("pd0", "PD0"),
        ("PA_6", "PA6"),
        ("PK.15", "PK15"),
        ("PI4!", "PI4"),
        ("PB10^", "PB10"),
        ("PE0!o-", "PE0"),
        ("PWM1_2", "PWM1_2"),
        ("pwm2_4", "PWM2_4"),
        ("ADC1_1", "ADC1_1"),
        ("nc", "nc"),
        ("NC", "nc"),
    ];
    for (text, identity) in table {
        let pin = SmoothiePin::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(pin.identity(), *identity, "{text}");
    }
}

#[test]
fn modifiers_are_decoded() {
    let pin = SmoothiePin::parse("PC3!ov").expect("valid");
    assert_eq!(pin.signal, PinSignal::Gpio { port: 'C', number: 3 });
    assert!(pin.inverted && pin.open_drain);
    assert_eq!(pin.pull, Some(Pull::Down));
    assert_eq!(SmoothiePin::parse("PC3^-").expect("valid").pull, Some(Pull::Floating));
}

#[test]
fn rejected_pin_names() {
    for text in [
        "2.4", "1.30!", "", "P", "PL0", "PZ1", "PD16", "PD", "PD0x", "PD0 ", "PWM3_1", "PWM1_5", "PWM1_0",
        "PWM12", "PWM1_2!", "ADC2_1", "ADC1_12", "ADC1", "XD0", "board0",
    ] {
        assert!(SmoothiePin::parse(text).is_err(), "`{text}` must be rejected");
    }
}

#[test]
fn pin_ref_text_form() {
    let on_board = PinRef::from_text("board1:PD0");
    assert_eq!(on_board, PinRef::on_board(BoardId::from_index(1), "PD0"));
    assert_eq!(on_board.to_text(), "board1:PD0");
    // A prefix that is not a board id stays part of the pin text (and then fails the syntax check).
    let odd = PinRef::from_text("motor:PD0");
    assert_eq!((odd.board.as_ref(), odd.pin.as_str()), (None, "motor:PD0"));
    assert!(odd.parse_name().is_err());
    assert_eq!(PinRef::from_text("PWM1_2"), PinRef::new("PWM1_2"));
}
