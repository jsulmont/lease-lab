/// The decision the checking receiver makes for one write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Accept,
    Refuse,
}

/// A write is accepted when it carries a newer fencing token, or the same
/// token with a newer sequence. Everything else is stale.
pub fn decide(last_token: i64, last_seq: i64, token: i64, seq: i64) -> Decision {
    if token > last_token || (token == last_token && seq > last_seq) {
        Decision::Accept
    } else {
        Decision::Refuse
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_token_wins() {
        assert_eq!(decide(5, 10, 6, 1), Decision::Accept);
    }

    #[test]
    fn the_same_token_advances_the_sequence() {
        assert_eq!(decide(5, 10, 5, 11), Decision::Accept);
    }

    #[test]
    fn a_repeated_sequence_is_refused() {
        assert_eq!(decide(5, 10, 5, 10), Decision::Refuse);
    }

    #[test]
    fn a_stale_token_is_refused_even_with_a_newer_sequence() {
        assert_eq!(decide(5, 10, 4, 999), Decision::Refuse);
    }

    #[test]
    fn the_genesis_write_is_accepted() {
        assert_eq!(decide(-1, -1, 0, 0), Decision::Accept);
    }
}
