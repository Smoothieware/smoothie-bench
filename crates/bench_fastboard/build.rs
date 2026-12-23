//! Build the pinned editor, replacing only its FreeRTOS console transport.
use std::{env, fs, path::PathBuf};

fn main() {
    let source = "../../third_party/SmoothieV2/Firmware/src/libs/ecce.cpp";
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-changed=editor_transport.cpp");
    let text = fs::read_to_string(source).expect("stage the pinned SmoothieV2 source before building Fast");
    let (body, _) = text.split_once("#include \"FreeRTOS.h\"").expect("ECCE input boundary");
    let (before, rest) = body.split_once("const size_t bufsz= 132;").expect("ECCE console buffer");
    let (_, after) = rest.split_once("if (setjmp(jump_buffer)").expect("ECCE error handler");
    let editor = format!("{before}if (setjmp(jump_buffer){after}")
        .replace("#include \"RingBuffer.h\"", "")
        .replace("#include \"main.h\"", "")
        .replace("RingBuffer<char> inbuf;", "")
        .replace("inbuf.deallocate();", "")
        .replace("free(buffer);", "");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output")).join("ecce.cpp");
    fs::write(&output, editor + include_str!("editor_transport.cpp")).expect("stage ECCE");
    cc::Build::new().cpp(true).std("c++17").warnings(false).file(output).compile("ecce");
}
