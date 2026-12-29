use std::path::Path;
use std::process;

/// Prints the `[[trusted]]` lines to add to `~/.config/safe-chains.toml`. Writes nothing.
pub fn run_trust(folder: &str) -> ! {
    match safe_chains::registry::read_for_trust(Path::new(folder)) {
        Ok(plan) => {
            for name in &plan.replaces_builtin {
                eprintln!("Warning: command {name} (replaces built-in)");
            }
            print!("# Add these lines to ~/.config/safe-chains.toml\n{}", safe_chains::suggest::pin_block(&plan.canon_dir, &plan.sha256));
            process::exit(0);
        }
        Err(err) => {
            eprintln!("safe-chains trust: {err}");
            process::exit(1);
        }
    }
}
