//! New session ids.
//!
//! Ports `backend/src/core/features/generateSessionId.ts` and its test. The CLI names a session by
//! a UUID v4 (`--session-id <id>`), so the id is the canonical lower-case 8-4-4-4-12 form with
//! version digit `4` and variant digit `8`, `9`, `a` or `b`. The TypeScript built it by hand from
//! `Math.random`; the `uuid` crate draws from the operating system's generator.

pub fn generate_session_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn returns_a_valid_uuid_v4_string() {
        let id = generate_session_id();
        let groups: Vec<&str> = id.split('-').collect();
        assert_eq!(
            groups.iter().map(|g| g.len()).collect::<Vec<_>>(),
            vec![8, 4, 4, 4, 12]
        );
        assert!(id
            .chars()
            .all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c)));
    }

    #[test]
    fn always_has_4_as_the_version_digit() {
        for _ in 0..20 {
            assert_eq!(generate_session_id().as_bytes()[14], b'4');
        }
    }

    #[test]
    fn always_has_valid_variant_bits() {
        for _ in 0..20 {
            let id = generate_session_id();
            assert!(['8', '9', 'a', 'b'].contains(&(id.as_bytes()[19] as char)));
        }
    }

    #[test]
    fn generates_unique_ids() {
        let ids: HashSet<String> = (0..100).map(|_| generate_session_id()).collect();
        assert_eq!(ids.len(), 100);
    }

    #[test]
    fn has_length_36() {
        assert_eq!(generate_session_id().len(), 36);
    }
}
