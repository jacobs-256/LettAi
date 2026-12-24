//! The one development page origin this process may embed and call.
//!
//! Release builds never allow it. A debug build allows only the port chosen
//! when this process started (`LETTAI_DEV_PORT`, otherwise 5173), on
//! `127.0.0.1` and `localhost`. The value is read once so a later environment
//! change cannot widen the check.

use std::sync::OnceLock;

pub(crate) const DEFAULT_DEV_PORT: u16 = 5173;

pub(crate) fn development_port_from(raw: Option<&str>) -> u16 {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<u16>().ok())
        .filter(|port| *port > 0)
        .unwrap_or(DEFAULT_DEV_PORT)
}

pub(crate) fn development_port() -> u16 {
    static PORT: OnceLock<u16> = OnceLock::new();
    *PORT.get_or_init(|| development_port_from(std::env::var("LETTAI_DEV_PORT").ok().as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unset_or_invalid_port_stays_on_the_default() {
        assert_eq!(development_port_from(None), DEFAULT_DEV_PORT);
        assert_eq!(development_port_from(Some("")), DEFAULT_DEV_PORT);
        assert_eq!(development_port_from(Some("nope")), DEFAULT_DEV_PORT);
        assert_eq!(development_port_from(Some("0")), DEFAULT_DEV_PORT);
        assert_eq!(development_port_from(Some(" 5174 ")), 5174);
    }
}
