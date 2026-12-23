//! Everything in ClipStack that does not need a screen: what a clip is, how it
//! is stored, how it is searched and when it expires.

pub mod classify;
pub mod query;
pub mod settings;
pub mod store;
pub mod text;
pub mod version;

pub use classify::{Capture, Representation, uti};
pub use query::Query;
pub use settings::{Arrangement, Hotkey, Look, PanelPosition, Settings, Theme, Tint};
pub use store::{Clip, Inserted, Retention, Row, Store};
pub use version::Version;

/// What a clip mainly is. Stored as an integer, so the values must not change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i64)]
pub enum Kind {
    Text = 0,
    Link = 1,
    Image = 2,
    File = 3,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Text, Kind::Link, Kind::Image, Kind::File];

    pub fn from_i64(v: i64) -> Kind {
        match v {
            1 => Kind::Link,
            2 => Kind::Image,
            3 => Kind::File,
            _ => Kind::Text,
        }
    }
}
