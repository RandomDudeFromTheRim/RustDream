use super::*;
use crate::net::frame::encode_c2s;

#[test]
fn incomplete_frame_pressure_releases_capacity_for_other_clients() {
    let mut server = server(super::super::limits::NetLimits {
        total_buffer_bytes: 96,
        ..Default::default()
    });
    let mut peers = Vec::new();
    for _ in 0..4 {
        peers.push(active(&mut server));
    }
    for client in &mut server.clients[..3] {
        client.phase = Phase::ServerTopic;
        let mut partial = vec![0, 0, 0, 0xa0, 0, 6, 0, 0x81, 0, 0, 0, 80];
        partial.resize(32, 0);
        client.reader.feed(&partial);
    }
    peers[3]
        .write_all(&encode_c2s(0, C2S_TOPIC, b"ok", 123).unwrap())
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while server.topics.is_empty() {
        server.poll(Duration::ZERO).unwrap();
        assert!(
            Instant::now() < deadline,
            "receive capacity did not recover"
        );
        std::thread::yield_now();
    }
    assert_eq!(server.clients.len(), 3);
    assert_eq!(server.topics[0].href, "ok");
}

#[test]
fn full_receive_budget_with_complete_frames_does_not_evict_links() {
    let mut server = server(super::super::limits::NetLimits {
        total_buffer_bytes: 16,
        ..Default::default()
    });
    let _a = active(&mut server);
    let _b = active(&mut server);
    for client in &mut server.clients {
        let packet = encode_c2s(0, C2S_TOPIC, b"a", 123).unwrap();
        assert_eq!(packet.len(), 8);
        client.reader.feed(&packet);
    }
    server.poll(Duration::ZERO).unwrap();
    assert_eq!(server.clients.len(), 2);
    assert_eq!(server.topics.len(), 2);
}

fn server(limits: super::super::limits::NetLimits) -> Server {
    Server::bind(ServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        limits,
        ..ServerConfig::default()
    })
    .unwrap()
}

fn connect(server: &mut Server) -> TcpStream {
    let before = server.clients.len();
    let peer = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while server.clients.len() == before {
        server.poll(Duration::ZERO).unwrap();
        assert!(
            Instant::now() < deadline,
            "listener did not accept the test connection"
        );
        std::thread::yield_now();
    }
    peer
}

fn active(server: &mut Server) -> TcpStream {
    let peer = connect(server);
    let client = server.clients.last_mut().unwrap();
    client.phase = Phase::Active;
    client.key = Some(123);
    client.reader.set_mode(C2sMode::Sequenced);
    peer
}

#[test]
fn admission_caps_connections_without_disturbing_existing_links() {
    let mut server = server(super::super::limits::NetLimits {
        max_connections: 1,
        ..Default::default()
    });
    let _first = connect(&mut server);
    let id = server.clients[0].conn_id;
    let mut second = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    second.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        server.poll(Duration::ZERO).unwrap();
        match second.read(&mut [0u8; 1]) {
            Ok(0) => break,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
                ) =>
            {
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            result => panic!("unexpected admission response: {result:?}"),
        }
        assert!(
            Instant::now() < deadline,
            "excess connection was not rejected"
        );
        std::thread::yield_now();
    }
    assert_eq!(server.clients.len(), 1);
    assert_eq!(server.clients[0].conn_id, id);
}

#[test]
fn oversized_preadmission_header_is_rejected_without_its_body() {
    let mut server = server(Default::default());
    let _peer = connect(&mut server);
    server.clients[0]
        .reader
        .feed(&[0x00, 0xa0, 0, 6, 0, 1, 0, 1, 0, 0]);
    server.poll(Duration::ZERO).unwrap();
    assert!(server.clients.is_empty());
}

#[test]
fn frame_budget_defers_fifo_and_services_other_clients_even_after_eof() {
    let mut server = server(super::super::limits::NetLimits {
        frames_per_poll: 2,
        ..Default::default()
    });
    let _first = active(&mut server);
    let _second = active(&mut server);
    for n in 0..5 {
        server.clients[0]
            .reader
            .feed(&encode_c2s(n, C2S_TOPIC, format!("a{n}").as_bytes(), 123).unwrap());
    }
    server.clients[0].read_eof = true;
    server.clients[1]
        .reader
        .feed(&encode_c2s(0, C2S_TOPIC, b"b", 123).unwrap());
    server.poll(Duration::ZERO).unwrap();
    assert_eq!(
        server
            .topics
            .iter()
            .map(|t| t.href.as_str())
            .collect::<Vec<_>>(),
        ["a0", "a1", "b"]
    );
    assert_eq!(server.clients.len(), 2);
    server.poll(Duration::ZERO).unwrap();
    server.poll(Duration::ZERO).unwrap();
    assert_eq!(
        server
            .topics
            .iter()
            .map(|t| t.href.as_str())
            .collect::<Vec<_>>(),
        ["a0", "a1", "b", "a2", "a3", "a4"]
    );
    assert_eq!(server.clients.len(), 1);
}

#[test]
fn receive_budget_defers_socket_bytes_without_losing_commands() {
    let mut server = server(super::super::limits::NetLimits {
        read_bytes_per_poll: 7,
        ..Default::default()
    });
    let mut peer = active(&mut server);
    peer.set_nodelay(true).unwrap();
    let packet = encode_c2s(0, C2S_TOPIC, b"complete", 123).unwrap();
    peer.write_all(&packet).unwrap();
    peer.shutdown(std::net::Shutdown::Write).unwrap();
    server.poll(Duration::ZERO).unwrap();
    assert!(server.topics.is_empty());
    for _ in 0..1000 {
        if server.clients.is_empty() {
            break;
        }
        server.poll(Duration::ZERO).unwrap();
        std::thread::yield_now();
    }
    assert!(server.clients.is_empty());
    assert_eq!(server.topics.len(), 1);
    assert_eq!(server.topics[0].href, "complete");
}

#[test]
fn configured_receive_buffer_rejects_an_unfinishable_frame() {
    let mut server = server(super::super::limits::NetLimits {
        buffer_bytes: 64,
        ..Default::default()
    });
    let _peer = active(&mut server);
    server.clients[0].reader.feed(&[0, 0, 0, 0x81, 1, 0]);
    server.poll(Duration::ZERO).unwrap();
    assert!(server.clients.is_empty());
}

#[test]
fn output_budget_combines_socket_and_deferred_ui_without_dropping_live_frames() {
    let mut server = server(Default::default());
    let _peer = active(&mut server);
    let client = &mut server.clients[0];
    client.max_out_bytes = 16;
    client.send_raw_frame(1, vec![1; 4]);
    client.send(S2C_OUTPUT, &[2; 3]);
    assert_eq!(client.out.len() + client.pending_ui_bytes, 16);
    assert!(!client.output_overflow);
    client.skin_installed();
    assert_eq!(client.out.len(), 16);
    assert!(client.pending_ui.is_empty());
    client.send_raw_frame(1, Vec::new());
    assert!(client.output_overflow);
    assert_eq!(client.out.len(), 16);
    assert_eq!(
        client.flush().unwrap_err().kind(),
        io::ErrorKind::ConnectionAborted
    );
}

#[test]
fn output_overflow_ends_only_the_affected_connection() {
    let mut server = server(Default::default());
    let _first = active(&mut server);
    let _second = active(&mut server);
    let survivor = server.clients[1].conn_id;
    server.clients[0].max_out_bytes = 4;
    server.clients[0].send(S2C_KEEPALIVE, &[]);
    server.poll(Duration::ZERO).unwrap();
    assert_eq!(server.clients.len(), 1);
    assert_eq!(server.clients[0].conn_id, survivor);
}

#[test]
fn dd_auth_frames_obey_the_same_output_budget() {
    let mut server = server(Default::default());
    let _peer = connect(&mut server);
    let client = &mut server.clients[0];
    client.max_out_bytes = 8;
    client
        .queue_oracle_frame(&Frame::new(1, vec![0; 4]))
        .unwrap();
    assert!(
        client
            .queue_oracle_frame(&Frame::new(1, Vec::new()))
            .is_err()
    );
    assert_eq!(client.out.len(), 8);
    assert!(client.output_overflow);
}

#[test]
fn excess_resource_declarations_fail_explicitly() {
    let mut server = server(Default::default());
    let _peer = active(&mut server);
    server.clients[0]
        .reader
        .feed(&encode_c2s(0, C2S_RESDECLARE, &0u32.to_le_bytes(), 123).unwrap());
    server.poll(Duration::ZERO).unwrap();
    assert!(server.clients.is_empty());
}
