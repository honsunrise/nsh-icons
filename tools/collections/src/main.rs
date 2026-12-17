use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = nsh_icons_collections_tool::default_repo_root();
    match nsh_icons_collections_tool::dispatch(&args, &root) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("collections: {msg}");
            ExitCode::FAILURE
        }
    }
}
