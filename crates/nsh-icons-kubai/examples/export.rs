//! Export a static SVG and the 61 sampled poses without starting NSH.
use nsh_icons_kubai::{Icon, IconStyle};
use std::{error::Error, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "folder".into());
    let out = PathBuf::from(args.next().unwrap_or_else(|| "target/kubai-export".into()));
    let icon = Icon::from_name(&name).ok_or_else(|| format!("Unknown icon: {name}"))?;
    std::fs::create_dir_all(&out)?;
    let style = IconStyle::default();
    std::fs::write(out.join(format!("{name}.svg")), icon.svg(style))?;
    let frames = icon.frames(style);
    for (index, frame) in frames.iter().enumerate() {
        std::fs::write(out.join(format!("{name}-{index:02}.svg")), frame)?;
    }
    println!(
        "Exported {name}: static SVG + {} poses to {}",
        frames.len(),
        out.display()
    );
    Ok(())
}
