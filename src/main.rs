mod cli;

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("__mcp-stdio")) {
        std::process::exit(run_mcp_stdio());
    }
    cli::main();
}

// Keep stdout untouched for the MCP protocol. No shell is involved.
fn run_mcp_stdio() -> i32 {
    let mut args = std::env::args_os().skip(2);
    let mut cwd = None;
    let mut variables = Vec::new();
    loop {
        match args.next().as_deref().and_then(|arg| arg.to_str()) {
            Some("--cwd") => match args.next() {
                Some(path) => cwd = Some(path),
                None => return 2,
            },
            Some("--env") => match (args.next(), args.next()) {
                (Some(key), Some(source)) => variables.push((key, source)),
                _ => return 2,
            },
            Some("--") => break,
            _ => return 2,
        }
    }
    let Some(program) = args.next() else {
        return 2;
    };
    let mut command = std::process::Command::new(program);
    command.args(args);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    for (key, source) in variables {
        let Some(value) = std::env::var_os(&source) else {
            eprintln!(
                "MCP environment variable {} is not set",
                source.to_string_lossy()
            );
            return 1;
        };
        command.env(key, value);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = command.exec();
        eprintln!("Cannot start MCP server: {error}");
        1
    }
    #[cfg(not(unix))]
    {
        match command.status() {
            Ok(status) => status.code().unwrap_or(1),
            Err(error) => {
                eprintln!("Cannot start MCP server: {error}");
                1
            }
        }
    }
}
