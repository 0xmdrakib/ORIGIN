use std::{env, io, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--version"] {
        println!("ORIGIN LSP {} (experimental)", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args == ["--help"] {
        println!(
            "usage: origin-lsp [--stdio]\nLSP over stdin/stdout; configure rootUri and initializationOptions.entry."
        );
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() && args != ["--stdio"] {
        eprintln!("usage: origin-lsp [--stdio]");
        return ExitCode::from(2);
    }
    match origin_lang::editor::serve(io::stdin().lock(), io::stdout().lock()) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("ORIGIN LSP transport failed: {error}");
            ExitCode::from(1)
        }
    }
}
