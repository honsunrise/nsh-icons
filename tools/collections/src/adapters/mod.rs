pub mod af;
pub mod common;
pub mod families;
pub mod gp;
pub mod hard;
pub mod motion_tsx;
pub mod qz;
pub mod struq;

use serde_json::Value;

use crate::sources::{ExtractedCollection, PublisherAccess};

pub fn collect(
    adapter: &str,
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    match adapter {
        "af" => af::collect(entry, access),
        "families" => families::collect(entry, access),
        "gp" => gp::collect(entry, access),
        "hard" => hard::collect(entry, access),
        "motion-tsx" => motion_tsx::collect(entry, access),
        "qz" => qz::collect(entry, access),
        "struq" => struq::collect(entry, access),
        other => Err(format!("unknown adapter {other:?}")),
    }
}
