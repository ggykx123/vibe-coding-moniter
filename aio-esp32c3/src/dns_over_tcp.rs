use core::net::{Ipv4Addr, SocketAddrV4};
use embassy_net::tcp::TcpSocket;
use embedded_io_async::{Read, Write};

/// Tiny implement of DNS-over-TCP, returns first A record. For multi addresses, the DNS Round Robin will get different results on every retry. Requires `buf.len() == 512`.
pub async fn query_type_a(
    stack: embassy_net::Stack<'_>,
    tcp_rx: &mut [u8],
    tcp_tx: &mut [u8],
    buf: &mut [u8],
    domain: &str,
) -> Result<Ipv4Addr, ()> {
    assert!(buf.len() == 512);
    const LIST: &[Ipv4Addr] = &[Ipv4Addr::new(223, 5, 5, 5), Ipv4Addr::new(8, 8, 8, 8)];
    for dns in LIST {
        buf.fill(0);
        buf[2] = 0x4b;
        buf[3] = 0x4d;
        buf[4] = 1;
        buf[7] = 1;
        let mut n = 14;
        for label in domain.as_bytes().split(|b| *b == b'.') {
            if label.is_empty() || label.len() > 63 || n + label.len() + 6 > buf.len() {
                return Err(());
            }
            buf[n] = label.len() as u8;
            n += 1;
            buf[n..n + label.len()].copy_from_slice(label);
            n += label.len();
        }
        buf[n + 2] = 1;
        buf[n + 4] = 1;
        n += 5;
        let query_len: [u8; 2] = ((n - 2) as u16).to_be_bytes();
        buf[0] = query_len[0];
        buf[1] = query_len[1];
        let mut socket = TcpSocket::new(stack, tcp_rx, tcp_tx);
        if socket.connect(SocketAddrV4::new(*dns, 53)).await.is_err() {
            continue;
        }
        if socket.write_all(&buf[..n]).await.is_err() || socket.flush().await.is_err() {
            continue;
        }
        let mut response_len = [0; 2];
        if socket.read_exact(&mut response_len).await.is_err() {
            continue;
        }
        let response_len = u16::from_be_bytes(response_len) as usize;
        if response_len > buf.len() || socket.read_exact(&mut buf[..response_len]).await.is_err() {
            continue;
        }
        if response_len < 12 || buf[..4] != [0x4b, 0x4d, 0x81, 0x80] {
            continue;
        }
        let mut p = 12;
        while p < response_len && buf[p] != 0 {
            p += buf[p] as usize + 1;
        }
        p += 5;
        // only support compressed answer names, in my testing, all these work well: 1.1.1.1 | 8.8.8.8 | 223.5.5.5 | 114.114.114.114 | 101.226.4.6
        for _ in 0..buf[7] {
            if p + 16 > response_len || buf[p] & 0xc0 != 0xc0 {
                break;
            }
            let data_len = u16::from_be_bytes([buf[p + 10], buf[p + 11]]) as usize;
            if buf[p + 2..p + 6] == [0, 1, 0, 1] && data_len == 4 {
                return Ok(Ipv4Addr::new(
                    buf[p + 12],
                    buf[p + 13],
                    buf[p + 14],
                    buf[p + 15],
                ));
            }
            p += 12 + data_len;
        }
    }
    Err(())
}
