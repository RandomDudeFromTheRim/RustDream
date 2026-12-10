use super::tests::loopback_client;
use super::*;

const OLD: (u16, u16) = (15, 15);
const NEW: (u16, u16) = (19, 15);

fn target(mob: u32, view: (u16, u16)) -> ViewTarget {
    ViewTarget { mob, eye: mob, pos: Some((20, 20, 0)), dir: 2, view,
        eye_perspective: false, mob_mapped: true }
}

fn connected() -> (Server, TcpStream) {
    let mut server = Server::bind(ServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(), ..Default::default()
    }).unwrap();
    let mut world = crate::net::wire::capture_world_for_tests();
    world.width = 60;
    world.height = 60;
    world.turf_ids = vec![1; 3600];
    world.turf_appids = vec![2; 3600];
    world.turf_area_index = vec![0; 3600];
    server.set_world(world);
    let (mut client, peer) = loopback_client();
    client.phase = Phase::Active;
    client.key = Some(123);
    client.skin_sent = true;
    client.sent_refresh = true;
    client.player_ready = true;
    client.self_mob = Some(900);
    client.player_x = 20;
    client.player_y = 20;
    client.player_dir = 2;
    client.view = Some(ClientView::from_viewport(900, 20, 20, 0, 2,
        Viewport::from_view(OLD.0, OLD.1)));
    client.view_sent = client.view.clone();
    client.send(0x003e, &server.world.as_ref().unwrap()
        .bounds_body_with(true, Viewport::from_view(OLD.0, OLD.1)));
    client.out.clear();
    server.clients.push(client);
    (server, peer)
}

fn frames(client: &mut Client) -> Vec<(u16, Vec<u8>)> {
    let mut reader = super::super::frame::FrameReader::new();
    reader.feed(&std::mem::take(&mut client.out));
    let mut result = Vec::new();
    while let Some(frame) = reader.next().unwrap() {
        result.push((frame.typ, super::super::cipher::decrypt_body(&frame.payload, 123).unwrap()));
    }
    result
}

fn assert_announced(frames: &[(u16, Vec<u8>)], expected: &[u8]) {
    let announcements: Vec<_> = frames.iter().enumerate()
        .filter(|(_, (typ, _))| *typ == 0x003e).collect();
    assert_eq!(announcements.len(), 1, "changed footprint must be announced once");
    let (index, (_, body)) = announcements[0];
    assert_eq!(body, expected);
    let grid = frames.iter().position(|(typ, _)| matches!(typ, 0x0020 | 0x0061))
        .expect("a full refresh must publish a grid");
    assert!(index < grid, "bounds must precede the grid that uses them");
}

#[test]
fn reset_view_announces_new_bounds_before_grids() {
    crate::runtime::with_test_vm(|vm| {
        for reset in 0..3 {
            let (mut server, _peer) = connected();
            let wanted = target(if reset == 0 { 901 } else { 900 }, NEW);
            match reset {
                0 => { assert!(server.bind_target(1, wanted, None)); }
                1 => { server.set_world(server.world.as_ref().unwrap().clone()); }
                _ => { server.clients[0].view_sent = None; }
            }
            assert!(server.resync_view(vm, 1, wanted));
            let expected = server.world.as_ref().unwrap()
                .bounds_body_with(true, Viewport::from_view(NEW.0, NEW.1));
            assert_announced(&frames(&mut server.clients[0]), &expected);
            assert!(server.resync_view(vm, 1, wanted));
            assert!(!frames(&mut server.clients[0]).iter().any(|(typ, _)| *typ == 0x003e));
        }
    });
}

#[test]
fn unchanged_bounds_survive_snapshot_replacement() {
    crate::runtime::with_test_vm(|vm| {
        let (mut server, _peer) = connected();
        server.set_world(server.world.as_ref().unwrap().clone());
        assert!(server.resync_view(vm, 1, target(900, OLD)));
        let sent = frames(&mut server.clients[0]);
        assert!(sent.iter().any(|(typ, _)| *typ == 0x0020));
        assert!(!sent.iter().any(|(typ, _)| *typ == 0x003e));
    });
}

#[test]
fn rebinding_defers_new_footprint_until_view_sync() {
    let (mut server, _peer) = connected();
    assert!(server.bind_target(1, target(901, NEW), None));
    assert_eq!(server.clients[0].view.as_ref().unwrap().viewport(),
        Viewport::from_view(OLD.0, OLD.1));
}

#[test]
fn movement_after_snapshot_reset_keeps_full_refresh_pending() {
    crate::runtime::with_test_vm(|vm| {
        let (mut server, _peer) = connected();
        server.set_world(server.world.as_ref().unwrap().clone());
        assert!(server.apply_moved_to(1, 900, (21, 20, 0), 4));
        frames(&mut server.clients[0]);
        assert!(server.resync_view(vm, 1, ViewTarget {
            pos: Some((21, 20, 0)), dir: 4, ..target(900, OLD)
        }));
        assert!(frames(&mut server.clients[0]).iter().any(|(typ, _)| *typ == 0x0020),
            "movement must not cancel the pending snapshot refresh");
    });
}
