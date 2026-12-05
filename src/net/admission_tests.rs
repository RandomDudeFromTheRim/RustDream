use super::*;
use crate::net::frame::encode_c2s;

fn server(limits: super::super::limits::NetLimits) -> Server {
    Server::bind(ServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        limits,
        ..ServerConfig::default()
    })
    .unwrap()
}

fn connect(server: &mut Server) -> TcpStream {
    let peer = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    server.poll(Duration::ZERO).unwrap();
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
    let _second = connect(&mut server);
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
