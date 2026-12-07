use playground::{Backend, frontend};
use sodigy_cli::{self, ArgParser, ArgType, Error as CliError};

enum CliCommand {
    Backend {
        sodigy_bin: String,
        session_dir: String,
        project_dir: String,
        timeout: f32,
    },
    Frontend {
        session_dir: String,
        length_limit: usize,
    },
}

fn main() {
    match main_(&std::env::args().collect::<Vec<_>>()) {
        Ok(command) => match command {
            CliCommand::Backend {
                sodigy_bin,
                session_dir,
                project_dir,
                timeout,
            } => {
                let mut backend = Backend::new(sodigy_bin, session_dir, project_dir, timeout).unwrap();
                backend.run().unwrap();
            },
            CliCommand::Frontend {
                session_dir,
                length_limit,
            } => {
                let config = frontend::Config {
                    session_dir,
                    length_limit,
                };
                frontend::run(config);
            },
        },
        Err(e) => {
            let message = e.kind.render();
            eprintln!(
                "cli error: {message}{}",
                if let Some(span) = &e.span {
                    format!("\n\n{}", sodigy_cli::underline_span(span))
                } else {
                    String::new()
                },
            );

            std::process::exit(12)
        },
    }
}

fn main_(args: &[String]) -> Result<CliCommand, CliError> {
    match args.get(1).map(|a| a.as_str()) {
        Some("backend") => {
            let parsed_args = ArgParser::new()
                .arg_flag("--sodigy-bin", ArgType::String)
                .arg_flag("--session-dir", ArgType::String)
                .arg_flag("--project-dir", ArgType::String)
                .arg_flag("--timeout", ArgType::Float { min: Some(0.0), max: Some(999.0) })
                .parse(args, 2)?;

            let sodigy_bin = parsed_args.arg_flags.get("--sodigy-bin").unwrap().to_string();
            let session_dir = parsed_args.arg_flags.get("--session-dir").unwrap().to_string();
            let project_dir = parsed_args.arg_flags.get("--project-dir").unwrap().to_string();
            let timeout = parsed_args.arg_flags.get("--timeout").unwrap().parse::<f32>().unwrap();
            Ok(CliCommand::Backend {
                sodigy_bin,
                session_dir,
                project_dir,
                timeout,
            })
        },
        Some("frontend") => {
            let parsed_args = ArgParser::new()
                .arg_flag("--session-dir", ArgType::String)
                .arg_flag("--length-limit", ArgType::Integer { min: Some(0), max: Some(16777216) })
                .parse(args, 2)?;

            let session_dir = parsed_args.arg_flags.get("--session-dir").unwrap().to_string();
            let length_limit = parsed_args.arg_flags.get("--length-limit").unwrap().parse::<usize>().unwrap();
            Ok(CliCommand::Frontend {
                session_dir,
                length_limit,
            })
        },
        _ => todo!(),
    }
}

