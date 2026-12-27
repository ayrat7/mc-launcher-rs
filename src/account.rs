use md5::{Digest, Md5};
use uuid::Uuid;

/// Совпадает с Java `UUID.nameUUIDFromBytes("OfflinePlayer:<ник>")`.
pub fn offline_uuid(name: &str) -> Uuid {
    let hash: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    uuid::Builder::from_md5_bytes(hash).into_uuid()
}

pub fn valid_username(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_minecraft_offline_uuid() {
        assert_eq!(
            offline_uuid("Notch").to_string(),
            "b50ad385-829d-3141-a216-7e7d7539ba7f"
        );
    }

    #[test]
    fn validates_names() {
        assert!(valid_username("Steve_1"));
        assert!(!valid_username("ab"));
        assert!(!valid_username("Игрок"));
    }
}
