//! Random tokens. The database keeps only their hashes, so that a copy of it
//! lets nobody in.

use sha2::{Digest, Sha256};

/// Without letters and digits that look alike.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    bytes
}

/// For a cookie or a node.
pub fn token() -> String {
    hex::encode(random::<32>())
}

/// Part of a link that a person may have to type: `K7M4-Q2XP-9TRA`.
pub fn code() -> String {
    groups(random::<12>())
}

/// Names a page for new servers in a command: `K7M4-Q2XP`. It lets nobody in.
pub fn short_code() -> String {
    groups(random::<8>())
}

fn groups<const N: usize>(bytes: [u8; N]) -> String {
    let letters = bytes.map(|byte| ALPHABET[usize::from(byte % 32)] as char);
    let groups: Vec<String> = letters
        .chunks(4)
        .map(|group| group.iter().collect())
        .collect();
    groups.join("-")
}

pub fn is_code(text: &str) -> bool {
    text.len() == 14
        && text.bytes().enumerate().all(|(at, byte)| match at {
            4 | 9 => byte == b'-',
            _ => ALPHABET.contains(&byte),
        })
}

pub fn hash(secret: &str) -> [u8; 32] {
    Sha256::digest(secret).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_recognised() {
        let code = code();
        assert!(is_code(&code), "{code}");
        assert_ne!(code, super::code());
        assert!(!is_code("app.js"));
        assert!(!is_code("K7M4-Q2XP-9TR0"));
    }
}
