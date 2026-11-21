//! Per-client map view.
//!
//! The wire layer's boot snapshot is authoritative for the initial scene, but a
//! client's view must follow its own bound mob: `client.eye`/`client.mob`, the
//! mob's current z, and the world's view dimensions. Keeping that state here
//! avoids baking the lobby fixture's coordinates into movement and refresh
//! packets.

use super::wire::{EyeState, WireWorld};

/// What one connection currently believes about its place in the map.
///
/// `Clone` equality compares the fields a client can see, so the server can
/// keep the last *transmitted* view separately from the desired one.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientView {
    /// VM object id of `client.mob`, or 0 before the VM binds one.
    pub mob: u32,
    /// VM object id of `client.eye`; usually the same as `mob`.
    pub eye: u32,
    /// Wire (zero-based) coordinates of the view centre.
    pub x: u16,
    pub y: u16,
    pub z: u16,
    pub dir: u8,
    /// Eye/vision values of the mob this connection is bound to. The boot
    /// snapshot may describe a different preview mob, especially on TG where
    /// `/client/New` swaps the player after the snapshot was built.
    pub eye_state: EyeState,
    /// The viewport dimensions from `world.view` plus stock's border.
    pub view_w: u16,
    pub view_h: u16,
    /// The window dimensions stock DD reports in `0x003e`.
    pub win_w: u16,
    pub win_h: u16,
}

impl ClientView {
    pub fn new(world: &WireWorld) -> Self {
        Self {
            mob: world.player.object_id,
            eye: world.player.object_id,
            x: world.player.x,
            y: world.player.y,
            z: world.player.z,
            dir: world.player.dir,
            eye_state: world.eye_state(),
            view_w: world.view_w,
            view_h: world.view_h,
            win_w: world.win_w,
            win_h: world.win_h,
        }
    }

    /// Re-centre the view on a VM turf. `x`/`y`/`z` are 1-based map coordinates.
    pub fn focus_turf(&mut self, x: i32, y: i32, z: i32) {
        self.x = wire_axis(x);
        self.y = wire_axis(y);
        self.z = wire_axis(z);
    }

    pub fn focus_mob(&mut self, mob: u32) {
        self.mob = mob;
        self.eye = mob;
    }

    /// Adopt a replacement snapshot's view/window dimensions without losing the
    /// mob and coordinates this client is already focused on.
    pub fn set_world_dimensions(&mut self, world: &WireWorld) {
        self.view_w = world.view_w;
        self.view_h = world.view_h;
        self.win_w = world.win_w;
        self.win_h = world.win_h;
    }
}

/// Map coordinates are 1-based in the VM and 0-based on the wire. Clamp rather
/// than wrap so a missing coordinate never turns into a huge viewport origin.
fn wire_axis(value: i32) -> u16 {
    value.saturating_sub(1).clamp(0, i32::from(u16::MAX)) as u16
}
