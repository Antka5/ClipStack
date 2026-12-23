//! Version numbers, as written in release names.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// Reads "1.2.3" or "v1.2.3". Anything else is not a version we publish.
    pub fn parse(s: &str) -> Option<Version> {
        let mut parts = s.strip_prefix('v').unwrap_or(s).split('.');
        let mut next = || {
            let p = parts.next()?;
            // `parse` alone would accept "+1".
            p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten()
        };
        let v = Version([next()?, next()?, next()?]);
        parts.next().is_none().then_some(v)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_numbers_not_text() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("0.1.10") > v("0.1.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v0.1.1"), v("0.1.1"));
        assert_eq!(v("v0.1.1").to_string(), "0.1.1");
    }

    #[test]
    fn refuses_anything_else() {
        for s in ["", "v", "1.2", "1.2.3.4", "1.2.x", "1.2.3-beta", "+1.2.3", "1..3", "../1.2.3", "1.2.99999999999"] {
            assert_eq!(Version::parse(s), None, "{s}");
        }
    }
}
