//! ICMP echo probes over raw sockets (the unit has CAP_NET_RAW and nothing else). No listener is needed on the far side:
//! the kernel of the gateway answers.

use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::io;
use std::mem::MaybeUninit;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for c in data.chunks(2) {
        sum += u32::from(u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]));
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

fn request(kind: u8, id: u16, seq: u16, sum: bool) -> Vec<u8> {
    let mut p = vec![
        kind,
        0,
        0,
        0,
        (id >> 8) as u8,
        id as u8,
        (seq >> 8) as u8,
        seq as u8,
    ];
    p.extend_from_slice(b"cygg");
    if sum {
        let c = checksum(&p);
        p[2..4].copy_from_slice(&c.to_be_bytes());
    }
    p
}

fn wait(
    sock: &Socket,
    deadline: Instant,
    mut matches: impl FnMut(&[u8], &SockAddr) -> bool,
) -> bool {
    let mut buf = [MaybeUninit::<u8>::uninit(); 1500];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || sock.set_read_timeout(Some(left)).is_err() {
            return false;
        }
        match sock.recv_from(&mut buf) {
            Ok((n, from)) => {
                // SAFETY: recv_from initialised the first n bytes
                let data: Vec<u8> = buf[..n]
                    .iter()
                    .map(|b| unsafe { b.assume_init() })
                    .collect();
                if matches(&data, &from) {
                    return true;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return false
            }
            Err(_) => return false,
        }
    }
}

/// ICMPv6 echo to a mesh address. `id` tells concurrent probes apart.
pub fn echo_v6(target: Ipv6Addr, id: u16, timeout: Duration) -> io::Result<bool> {
    let sock = Socket::new(Domain::IPV6, Type::RAW, Some(Protocol::ICMPV6))?;
    // the kernel fills in the ICMPv6 checksum on a raw ICMPv6 socket
    let seq = 1;
    sock.send_to(
        &request(128, id, seq, false),
        &SockAddr::from(SocketAddr::new(target.into(), 0)),
    )?;
    let deadline = Instant::now() + timeout;
    Ok(wait(&sock, deadline, |d, from| {
        from.as_socket_ipv6().is_some_and(|a| *a.ip() == target)
            && d.len() >= 8
            && d[0] == 129
            && d[4..6] == id.to_be_bytes()
            && d[6..8] == seq.to_be_bytes()
    }))
}

/// ICMPv4 echo to an address inside a site's range (it goes through the tunnel and the current gateway).
pub fn echo_v4(target: Ipv4Addr, id: u16, timeout: Duration) -> io::Result<bool> {
    let sock = Socket::new(Domain::IPV4, Type::RAW, Some(Protocol::ICMPV4))?;
    let seq = 1;
    sock.send_to(
        &request(8, id, seq, true),
        &SockAddr::from(SocketAddr::new(target.into(), 0)),
    )?;
    let deadline = Instant::now() + timeout;
    Ok(wait(&sock, deadline, |d, from| {
        // a raw IPv4 socket delivers the IP header too
        let ihl = d.first().map_or(0, |b| usize::from(b & 0x0f) * 4);
        from.as_socket_ipv4().is_some_and(|a| *a.ip() == target)
            && d.len() >= ihl + 8
            && d[ihl] == 0
            && d[ihl + 4..ihl + 6] == id.to_be_bytes()
            && d[ihl + 6..ihl + 8] == seq.to_be_bytes()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_of_a_valid_packet_is_zero() {
        let p = request(8, 7, 1, true);
        assert_eq!(checksum(&p), 0);
    }
}
