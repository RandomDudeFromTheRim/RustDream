//! S2C `0x00f0`: an object's animate() step list.
//!
//! Layout for a 516.1667 client (DD's animate sender; Fugue `dec_s2c_00f0_animate.cpp`):
//!
//! ```text
//! [kind u8][ref u32][ver u16][delay f32][fresh u8][count u16]
//! per step:
//!   [from appid u32][to appid u32][time f32][loop i32][easing u8]
//!   [flags u8, with 0x80 set when a u16 of flags >> 16 follows]
//!   [delay f32]   first step of a sequence, or the step after a slice step
//!   [seq u16]
//!   [tag u32]     the message's first step when `fresh`, and every sequence's first step
//!   [command \0]  when flags has 0x10000000
//!   [slice f32]   when flags has 0x8
//! ```
//!
//! `delay` values are relative to the send time. `fresh` is 1 when the message holds
//! the object's whole step list (0 would mean "append these steps"). DD never sends
//! the internal 0x8000 bit, nor bit 31 for an object other than the one it reserves it
//! for.

use super::bytes::Writer;

pub const S2C_ANIMATE: u16 = 0x00f0;

/// One step as it goes on the wire.
#[derive(Clone, Debug, PartialEq)]
pub struct WireAnimStep {
    pub from: u32,
    pub to: u32,
    pub time: f32,
    pub loops: i32,
    pub easing: u8,
    pub flags: u32,
    /// Start time minus the send time.
    pub delay: f32,
    pub seq: u16,
    pub tag: u32,
    pub command: Option<String>,
    pub slice: f32,
}

const HEAD_FLAGS: u32 = 0x4000_0000 | 0x4;
const SLICE: u32 = 0x8;
const HAS_COMMAND: u32 = 0x1000_0000;

/// Build the `0x00f0` body for one object.
pub fn animate_body(kind: u8, reference: u32, ver: u16, steps: &[WireAnimStep]) -> Vec<u8> {
    let mut w = Writer::with_capacity(14 + steps.len() * 32);
    let delay = steps.first().map_or(0.0, |s| s.delay);
    w.u8(kind).u32le(reference).u16le(ver).f32le(delay).u8(1).u16le(steps.len() as u16);
    let mut want_tag = true;
    let mut after_slice = false;
    for step in steps {
        let flags = step.flags & !0x8000 & !0x8000_0000;
        w.u32le(step.from).u32le(step.to).f32le(step.time).u32le(step.loops as u32).u8(step.easing);
        if flags & 0xffff_0000 != 0 {
            w.u8((flags as u8) | 0x80).u16le((flags >> 16) as u16);
        } else {
            w.u8(flags as u8);
        }
        let head = flags & HEAD_FLAGS != 0;
        if head || after_slice {
            w.f32le(step.delay);
        }
        w.u16le(step.seq);
        if head {
            want_tag = true;
        }
        if want_tag {
            w.u32le(step.tag);
            want_tag = false;
        }
        if flags & HAS_COMMAND != 0 {
            w.cstr(step.command.as_deref().unwrap_or(""));
        }
        after_slice = flags & SLICE != 0;
        if after_slice {
            w.f32le(step.slice);
        }
    }
    w.finish()
}

thread_local! {
    /// Appearance ids each object's last frame named, held until the next one.
    static HELD: std::cell::RefCell<std::collections::HashMap<u32, Vec<u32>>> = Default::default();
    static NOTED: std::cell::RefCell<std::collections::HashSet<&'static str>> = Default::default();
}

/// Keep `appids` for `object`; returns the ids its previous frame held, to release.
pub fn retain_appids(object: u32, appids: Vec<u32>) -> Vec<u32> {
    HELD.with(|h| {
        let mut h = h.borrow_mut();
        if appids.is_empty() {
            h.remove(&object).unwrap_or_default()
        } else {
            h.insert(object, appids).unwrap_or_default()
        }
    })
}

/// Say once per kind that rustyond does not send a frame DD would send.
pub fn note_unsent(what: &'static str) {
    if NOTED.with(|n| n.borrow_mut().insert(what)) {
        eprintln!("[rustyond] animate(): no 0x00f0 frame is sent for {what} yet");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(flags: u32) -> WireAnimStep {
        WireAnimStep {
            from: 10, to: 11, time: 5.0, loops: 1, easing: 0, flags,
            delay: 0.0, seq: 3, tag: 0, command: None, slice: 0.0,
        }
    }

    #[test]
    fn empty_list_stops_the_animation() {
        let body = animate_body(2, 0x0200_0001, 7, &[]);
        assert_eq!(body, [2, 1, 0, 0, 2, 7, 0, 0, 0, 0, 0, 1, 0, 0]);
    }

    #[test]
    fn first_step_carries_the_tag_word() {
        let body = animate_body(2, 1, 1, &[step(0)]);
        // header 14 + from/to/time/loop 16 + easing 1 + flags 1 + seq 2 + tag 4
        assert_eq!(body.len(), 14 + 16 + 1 + 1 + 2 + 4);
        assert_eq!(&body[14 + 16 + 2..14 + 16 + 4], &[3, 0]);
    }

    #[test]
    fn chained_step_has_no_delay_or_tag() {
        let body = animate_body(2, 1, 1, &[step(0), step(0)]);
        assert_eq!(body.len(), 14 + 24 + 20);
    }

    #[test]
    fn head_step_with_high_flags() {
        let mut s = step(0x4000_0000 | 0x1000_0000);
        s.command = Some(".x".into());
        let body = animate_body(2, 1, 1, &[step(0), s]);
        let second = &body[14 + 24..];
        assert_eq!(second[17], 0x80);
        assert_eq!(&second[18..20], &0x5000u16.to_le_bytes());
        // delay f32, seq u16, tag u32, ".x\0"
        assert_eq!(second.len(), 20 + 4 + 2 + 4 + 3);
        assert_eq!(&second[30..], b".x\0");
    }
}
