//! Native tile-walker selection uses CRT randomness, separately from DM's MT.

use std::sync::Once;

unsafe extern "C" {
    #[link_name = "rand"]
    fn crt_rand() -> std::ffi::c_int;
    #[link_name = "srand"]
    fn crt_seed(seed: std::ffi::c_uint);
}

fn draw() -> u32 {
    // SAFETY: rand has no arguments or caller-owned storage.
    unsafe { crt_rand() as u32 }
}

fn combine() -> u32 {
    (draw().wrapping_shl(24) | draw().wrapping_shl(12) | draw()) & 0x7fff_ffff
}

pub(super) fn random31() -> u32 {
    static INITIALIZED: Once = Once::new();
    INITIALIZED.call_once(|| {
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default().as_secs() as u32;
        // SAFETY: srand accepts every unsigned seed; initialization runs on
        // the VM thread, as do the subsequent CRT draws.
        unsafe { crt_seed(seconds); }
        draw();
        let seed = std::process::id().wrapping_add(combine());
        unsafe { crt_seed(seed); }
        draw();
    });
    combine()
}

const CLOCKWISE: [i32; 8] = [4, 6, 2, 10, 8, 9, 1, 5];
const RANDOM_DIRS: [i32; 8] = [4, 5, 1, 9, 8, 10, 2, 6];

pub(super) fn random_direction() -> i32 {
    RANDOM_DIRS[(random31() & 7) as usize]
}

fn rotate(direction: i32, steps: i32) -> i32 {
    let Some(index) = CLOCKWISE.iter().position(|&dir| dir == direction) else {
        return random_direction();
    };
    CLOCKWISE[(index as i32 + steps).rem_euclid(8) as usize]
}

pub(super) fn opposite(direction: i32) -> i32 {
    // The native reversal consists of two quarter-turns, including its
    // random resolution of an invalid starting direction.
    rotate(rotate(direction, -2), -2)
}

pub(super) fn order(direction: i32) -> [i32; 8] {
    let mut bits = random31();
    let direction = match direction & 15 { 0 => 2, dir => dir };
    let mut out = [direction; 8];
    let (mut clockwise, mut counterclockwise) = (direction, direction);
    for step in 1..=3 {
        clockwise = rotate(clockwise, 1);
        counterclockwise = rotate(counterclockwise, -1);
        let (first, second) = if bits & 1 == 0 { (counterclockwise, clockwise) } else { (clockwise, counterclockwise) };
        out[step * 2 - 1] = first;
        out[step * 2] = second;
        bits >>= 1;
    }
    out[7] = rotate(clockwise, 1);
    out
}
