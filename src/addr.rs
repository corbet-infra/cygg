//! The mesh address of a node, derived from its public key (the same function as `addr_for_key` of the daemon).

use std::net::Ipv6Addr;

const ADDRESS_PREFIX: u8 = 0x02;

pub fn parse_key(hex: &str) -> Result<[u8; 32], String> {
    if hex.len() != 64 || !hex.is_ascii() {
        return Err(format!("key must be 64 hex digits: {hex:?}"));
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
            .map_err(|e| format!("bad key {hex:?}: {e}"))?;
    }
    Ok(out)
}

pub fn addr_for_key(key: &[u8; 32]) -> Ipv6Addr {
    let inv: Vec<u8> = key.iter().map(|b| !b).collect();
    let mut ones: usize = 0;
    let mut done = false;
    let mut temp = Vec::new();
    let (mut bits, mut n_bits) = (0u8, 0u8);
    for idx in 0..256 {
        let bit = (inv[idx / 8] >> (7 - idx % 8)) & 1;
        if !done && bit != 0 {
            ones += 1;
            continue;
        }
        if !done {
            done = true;
            continue;
        }
        bits = (bits << 1) | bit;
        n_bits += 1;
        if n_bits == 8 {
            temp.push(bits);
            bits = 0;
            n_bits = 0;
        }
    }
    let mut a = [0u8; 16];
    a[0] = ADDRESS_PREFIX;
    a[1] = ones.min(255) as u8;
    let n = temp.len().min(14);
    a[2..2 + n].copy_from_slice(&temp[..n]);
    Ipv6Addr::from(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    // pairs read from a running daemon (admin `getpeers`)
    #[test]
    fn matches_the_daemon() {
        for (key, addr) in [
            (
                "0b7250860b75c9705c16704ee30f13f9ecfe6b9d909068dee03677a0abc47438",
                "204:91b5:ef3e:9146:d1f4:7d31:f623:9e1d",
            ),
            (
                "fd1696da017bdcba47a3cab268ac20582f134f4a13872cdaff24dbb22cbe132e",
                "200:5d2:d24b:fd08:468b:70b8:6a9b:2ea7",
            ),
            (
                "9e783395bf1f17fd26fd3e06c83c5bd26cf15c62b7a77abf7bcd05cd5816a26e",
                "200:c30f:98d4:81c1:d005:b205:83f2:6f87",
            ),
        ] {
            assert_eq!(
                addr_for_key(&parse_key(key).unwrap()),
                addr.parse::<Ipv6Addr>().unwrap()
            );
        }
    }

    #[test]
    fn rejects_bad_keys() {
        assert!(parse_key("zz").is_err());
        assert!(parse_key(&"g".repeat(64)).is_err());
    }
}
