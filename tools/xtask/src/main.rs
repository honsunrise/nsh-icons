use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = dispatch(&args);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("xtask: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: &[String]) -> Result<(), String> {
    let Some((cmd, rest)) = args.split_first() else {
        print_help();
        return Ok(());
    };
    match cmd.as_str() {
        "website" => nsh_icons_xtask::website::dispatch(rest),
        "release" => nsh_icons_xtask::release::dispatch(rest),
        "kubai" => nsh_icons_xtask::kubai::dispatch(rest),
        "collections" => {
            nsh_icons_collections_tool::dispatch(rest, &nsh_icons_xtask::util::repo_root())
        }
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown xtask command: {other}")),
    }
}

fn print_help() {
    println!(
        "Usage: cargo xtask <command> [args]\n\n\
Commands:\n\
  website <build-packs|sync-icon-licenses|patch-web-aa>\n\
  release <bump-version|publish-crates|update-icons|version>\n\
  kubai   <generate|generate-nshm|extract-glyphs>\n\
  collections <fetch|generate|reproduce|sync-nshm|unpack>"
    );
}
