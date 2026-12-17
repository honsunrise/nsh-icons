pub mod bump_version;
pub mod publish_crates;
pub mod update_icons;

pub fn dispatch(args: &[String]) -> Result<(), String> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(
            "usage: cargo xtask release <bump-version|publish-crates|update-icons|version> [args]"
                .to_string(),
        );
    };
    match sub.as_str() {
        "bump-version" => bump_version::run(rest),
        "publish-crates" => publish_crates::run(rest),
        "update-icons" => update_icons::run(rest),
        "version" => {
            let root = crate::util::repo_root();
            let ver = bump_version::read_current_version(&root.join("Cargo.toml"))?;
            println!("{ver}");
            Ok(())
        }
        "-h" | "--help" => {
            println!(
                "Usage: cargo xtask release <bump-version|publish-crates|update-icons|version> [args]"
            );
            Ok(())
        }
        other => Err(format!("unknown release subcommand: {other}")),
    }
}
