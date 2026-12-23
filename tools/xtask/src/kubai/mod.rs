pub mod extract_glyphs;
pub mod generate;
pub mod generate_nshm;
pub mod line_recipe;
pub mod motion_codec;
pub mod normalize_filters;
pub mod outline_text;

pub fn dispatch(args: &[String]) -> Result<(), String> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(
            "usage: cargo xtask kubai <generate|generate-nshm|extract-glyphs> [args]".to_string(),
        );
    };
    match sub.as_str() {
        "generate" => generate::run(rest),
        "refresh-line" => line_recipe::run_refresh(rest),
        "generate-nshm" => generate_nshm::run(rest),
        "extract-glyphs" => extract_glyphs::run(rest),
        "-h" | "--help" => {
            println!(
                "Usage: cargo xtask kubai <generate|refresh-line|generate-nshm|extract-glyphs> [args]"
            );
            Ok(())
        }
        other => Err(format!("unknown kubai subcommand: {other}")),
    }
}
