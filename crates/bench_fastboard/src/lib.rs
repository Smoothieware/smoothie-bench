//! Fast board emulation (plan 31): a Rust re-implementation of a SmoothieV2 board. It speaks the firmware's
//! network protocol (HTTP, `/command`, `/upload`) and the bench record channel, executes G-code itself and reports
//! motion as whole planned moves (record kind 17) instead of single steps.
//!
//! Layout: [`gcode`] parses lines, [`console`] assembles them per connection, [`motion`] plans and executes moves,
//! [`net`] serves the sockets, [`sd`] maps `/sd`. The engine (one actor on simulated time) ties them together.
pub mod cfg;
pub mod cfmt;
pub mod channel;
pub mod console;
pub mod engine;
pub mod gcode;
pub mod modules;
pub mod motion;
pub mod net;
pub mod pins;
pub mod player;
pub mod robot;
pub mod sd;
