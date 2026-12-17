pub mod build_packs;
pub mod patch_web_aa;
pub mod sync_icon_licenses;

pub fn dispatch(args: &[String]) -> Result<(), String> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(
            "usage: cargo xtask website <build-packs|sync-icon-licenses|patch-web-aa> [args]"
                .to_string(),
        );
    };
    match sub.as_str() {
        "build-packs" => build_packs::run(rest),
        "sync-icon-licenses" => sync_icon_licenses::run(rest),
        "patch-web-aa" => patch_web_aa::run(rest),
        "-h" | "--help" => {
            println!(
                "Usage: cargo xtask website <build-packs|sync-icon-licenses|patch-web-aa> [args]"
            );
            Ok(())
        }
        other => Err(format!("unknown website subcommand: {other}")),
    }
}
