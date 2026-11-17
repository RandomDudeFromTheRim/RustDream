//! Self-keying additive stream cipher used for every post-handshake frame body
//! and for the handshake reply (Fugue net/cipher.cpp).
//!
//!   keystream byte = byte(key >> (sum & 31)), sum = running sum of plaintext bytes so far
//!   cipher[i] = plain[i] + sum + keystream; final sum is appended as a checksum byte.

/// Encrypt a plaintext body and append the 1-byte checksum.
pub fn encrypt_body(plain: &[u8], key: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(plain.len() + 1);
    let mut sum = 0u8;
    for &p in plain {
        out.push(p.wrapping_add(sum).wrapping_add((key >> (sum & 31)) as u8));
        sum = sum.wrapping_add(p);
    }
    out.push(sum);
    out
}

/// Same stream without the checksum byte (used for the 0x1a login body).
pub fn encrypt_body_no_checksum(plain: &[u8], key: u32) -> Vec<u8> {
    let mut out = encrypt_body(plain, key);
    out.pop();
    out
}

/// Inverse of `encrypt_body`. Returns `Err(())` on an empty body or a bad checksum.
pub fn decrypt_body(cipher: &[u8], key: u32) -> Result<Vec<u8>, ()> {
    if cipher.is_empty() {
        return Err(());
    }
    let n = cipher.len() - 1;
    let mut out = Vec::with_capacity(n);
    let mut sum = 0u8;
    for &c in &cipher[..n] {
        let p = c.wrapping_sub(sum).wrapping_sub((key >> (sum & 31)) as u8);
        out.push(p);
        sum = sum.wrapping_add(p);
    }
    if cipher[n] == sum {
        Ok(out)
    } else {
        Err(())
    }
}

pub fn decrypt_body_no_checksum(cipher: &[u8], key: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(cipher.len());
    let mut sum = 0u8;
    for &c in cipher {
        let p = c.wrapping_sub(sum).wrapping_sub((key >> (sum & 31)) as u8);
        out.push(p);
        sum = sum.wrapping_add(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_with_checksum() {
        for key in [0u32, 1, 0x71bd632f, 0xdead_beef, u32::MAX] {
            for plain in [&b""[..], &b"a"[..], b"hello world", &[0u8, 0xff, 0x42, 0x10][..]] {
                let c = encrypt_body(plain, key);
                assert_eq!(c.len(), plain.len() + 1);
                let d = decrypt_body(&c, key).unwrap();
                assert_eq!(d, plain);
            }
        }
    }

    #[test]
    fn bad_checksum_rejected() {
        let mut c = encrypt_body(b"abc", 0x1234);
        c[1] ^= 1;
        assert!(decrypt_body(&c, 0x1234).is_err());
        assert!(decrypt_body(&[], 0).is_err());
    }
}
