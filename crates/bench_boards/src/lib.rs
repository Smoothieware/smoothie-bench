//! Board fleet: definitions, validation, SD storage, firmware child launch and custody, and the
//! per-board user-mode network (libslirp port redirects). Copied from smoothie-server (plan 13).
#![allow(unsafe_code, missing_docs, unused, dead_code, clippy::pedantic, clippy::all)]

pub mod card_images;
pub mod child;
pub mod diagnostics;
pub mod fast_launch;
pub mod fleet;
pub mod fleet_cards;
pub mod harness;
pub mod identity;
pub mod mac;
pub mod output;
pub mod paths;
pub mod ports;
pub mod record_channel;
pub mod sandbox;
pub mod sd_image;
pub mod smoke;
pub mod storage;
pub mod user_network;
pub mod validation;
