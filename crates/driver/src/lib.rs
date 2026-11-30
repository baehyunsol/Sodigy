use sodigy_code_gen::Emit;
use sodigy_endec::Endec;
use sodigy_error::{
    CustomErrorLevel,
    DumpErrorOption,
    Error as SodigyError,
    ErrorLevel,
    Warning as SodigyWarning,
};
use sodigy_file::{FileId, FileKind, FileOrStd, ModulePath};
use sodigy_fs_api::{
    FileError,
    FileErrorKind,
    WriteMode,
    create_dir,
    create_dir_all,
    exists,
    join,
    read_bytes,
    remove_dir_all,
    write_bytes,
    write_string,
};
use sodigy_object_file::{ObjectFile, Profile, is_binary_object_file, parse as parse_object_file};
use sodigy_optimize::OptimizeLevel;
use sodigy_span::{ColorMode, Span};
use sodigy_stages::{STAGES, Stage};
use sodigy_timings::TimingsEntry;
use sodigy_utils::get_closest_string;
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Instant;

mod cli;
mod command;
mod error;
mod global_context;
mod ir_store;
mod log;
mod worker;

#[cfg(test)]
mod tests;

pub use cli::CliCommand;
pub use command::{Command, ValidateTokenSpans};
pub use error::Error;
pub use ir_store::{StoreIrAt, StoreIrOption};

use cli::parse_args;
use global_context::GlobalContext;
use ir_store::{store_ir_if_has_to, get_cached_ir};
use log::{
    dump_inter_hir_log,
    dump_inter_mir_log,
    dump_post_mir_log,
    dump_timings,
    store_inter_hir_log,
};
use worker::{Channel, MessageToMain, MessageToWorker, WorkerId, init_workers_and_channels};

// The compiler compiles a project module-by-module. This is the status
// of each module's compilation.
//
// If `path` is `foo.sdg`, `compile_stage` is `Hir` and `running` is `false`,
// hir for `foo.sdg` is complete and no worker is working on this module.
// If `path` is `foo.sdg`, `compile_stage` is `Hir` and `running` is `true`,
// 1 worker is working on this module and when the worker is done, hir for
// the module will be complete.
#[derive(Clone, Debug)]
pub struct ModuleCompileState {
    pub module_path: ModulePath,
    pub file_path: FileOrStd,
    pub span: Span,
    pub compile_stage: Stage,
    pub running: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Backend {
    Native,
    Interpret,
    MirInterpret,
}

pub fn main_(args: Vec<String>) {
    match parse_args(&args) {
        Ok(command) => match run_cli_command(command) {
            Ok(()) => {},
            Err(e) => {
                match &e {
                    Error::RuntimeError(_) => {
                        // TODO: what do I do here?
                    },
                    Error::CompileError => {
                        // The errors are already dumped!
                    },
                    Error::CliError => {
                        // The errors are already dumped!
                    },
                    Error::FileError(e) => {
                        eprintln!("FileError: {e:?}");
                    },
                    Error::DecodeError(e) => {
                        eprintln!("DecodeError: {e:?}");
                    },
                    Error::MpscError => {
                        eprintln!("MpscError");
                    },
                    Error::IrCacheNotFound(s) => {
                        eprintln!("IrCacheNotFound({s:?})");
                    },
                    Error::MiscError => {
                        eprintln!("Unknown Error");
                    },
                }

                std::process::exit(e.exit_code())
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

pub fn run_cli_command(command: CliCommand) -> Result<(), Error> {
    // TODO: make these configurable
    let src_dir = String::from("src/");
    let ir_dir = String::from("target");

    match &command {
        CliCommand::New { project_name } => {
            init_project(project_name)?;
            Ok(())
        },
        cli_command @ (
            CliCommand::Build {
                bytecode,
                optimize_level,
                custom_error_levels,
                graceful_shutdown,
                validate_token_spans,
                check_allocator,
                debug_bytecode,
                jobs,
                color,
                dump_post_mir_log,
                dump_timings,
                ..
            } | CliCommand::Run {
                bytecode,
                optimize_level,
                custom_error_levels,
                graceful_shutdown,
                validate_token_spans,
                check_allocator,
                debug_bytecode,
                jobs,
                color,
                dump_post_mir_log,
                dump_timings,
                ..
            } | CliCommand::Test {
                bytecode,
                optimize_level,
                custom_error_levels,
                graceful_shutdown,
                validate_token_spans,
                check_allocator,
                debug_bytecode,
                jobs,
                color,
                dump_post_mir_log,
                dump_timings,
                ..
            }
        ) => {
            // TODO: make these configurable
            let incremental_compilation = true;
            let quiet = false;
            let verify_built_ins = false;

            let (output_path, emit, backend, profile, run) = match cli_command {
                CliCommand::Run { backend, .. } => (
                    StoreIrAt::IntermediateDir,
                    None,
                    Some(*backend),
                    Profile::Run,
                    true,
                ),
                CliCommand::Test { backend, std_assertions, filters, .. } => (
                    StoreIrAt::IntermediateDir,
                    None,
                    Some(*backend),
                    Profile::Test { std_assertions: *std_assertions, filters: filters.clone() },
                    true,
                ),
                CliCommand::Build { output_path, emit, profile, .. } => (
                    StoreIrAt::File(output_path.to_string()),
                    Some(*emit),
                    None,
                    profile.clone(),
                    false,
                ),
                _ => unreachable!(),
            };

            match bytecode {
                Some(bytecode) => compile_bytecode(
                    bytecode.to_string(),
                    output_path,
                    emit,
                    backend,
                    ir_dir,
                    *color,
                    incremental_compilation,
                    *check_allocator,
                    *debug_bytecode,
                    run,
                    quiet,
                ),
                None => init_workers_and_compile(
                    src_dir,
                    output_path,
                    emit,
                    backend,
                    profile,
                    ir_dir,
                    *optimize_level,
                    custom_error_levels,
                    *dump_post_mir_log,
                    *dump_timings,
                    *graceful_shutdown,
                    *jobs,
                    *color,
                    incremental_compilation,
                    *validate_token_spans,
                    verify_built_ins,
                    *check_allocator,
                    *debug_bytecode,
                    run,
                    quiet,
                ),
            }
        },
        CliCommand::Check {
            bytecode,
            profile,
            custom_error_levels,
            graceful_shutdown,
            validate_token_spans,
            jobs,
            color,
            dump_post_mir_log,
            dump_timings,
        } => {
            // TODO: make these configurable
            let incremental_compilation = true;
            let verify_built_ins = false;
            let quiet = false;

            match bytecode {
                Some(bytecode) => compile_bytecode(
                    bytecode.to_string(),
                    StoreIrAt::IntermediateDir,  // output_path
                    None,  // emit
                    None,  // backend
                    ir_dir,
                    *color,
                    incremental_compilation,
                    false,  // check_allocator
                    false,  // debug_bytecode
                    false,  // run
                    quiet,
                ),
                None => init_workers_and_compile(
                    src_dir,
                    StoreIrAt::IntermediateDir,  // output_path
                    None,  // emit
                    None,  // backend
                    profile.clone(),
                    ir_dir,
                    OptimizeLevel::None,
                    custom_error_levels,
                    *dump_post_mir_log,
                    *dump_timings,
                    *graceful_shutdown,
                    *jobs,
                    *color,
                    incremental_compilation,
                    *validate_token_spans,
                    verify_built_ins,
                    false,  // check_allocator
                    false,  // debug_bytecode
                    false,  // run
                    quiet,
                ),
            }
        },
        CliCommand::Interpret { bytecodes_path, check_allocator, debug_bytecode } => interpret(
            StoreIrAt::File(bytecodes_path.to_string()),
            *check_allocator,
            *debug_bytecode,
            &ir_dir,
            ColorMode::Never,  // TODO: make it configurable
            false,  // quiet (TODO: make it configurable)
        ),
        CliCommand::Clean => {
            if exists(&ir_dir) {
                remove_dir_all(&ir_dir)?;
            }

            Ok(())
        },
        CliCommand::Help { command, wrong_command } => {
            let wrong_command_str = match wrong_command {
                Some(command) => match get_closest_string(&CliCommand::all_commands(), command) {
                    Some(similar_command) => format!("There's no such command: `{command}`, but there's a similar command: `{similar_command}`.\n\n"),
                    None => format!("There's no such command: `{command}`.\n\n"),
                },
                None => String::new(),
            };

            let help = match command.as_ref().map(|c| c.as_str()) {
                Some("build") => include_str!("../../../docs/cli/build.txt"),
                Some("check") => include_str!("../../../docs/cli/check.txt"),
                Some("clean") => include_str!("../../../docs/cli/clean.txt"),
                Some("help") => include_str!("../../../docs/cli/help.txt"),
                Some("interpret") => include_str!("../../../docs/cli/interpret.txt"),
                Some("new") => include_str!("../../../docs/cli/new.txt"),
                Some("run") => include_str!("../../../docs/cli/run.txt"),
                Some("test") => include_str!("../../../docs/cli/test.txt"),
                None => include_str!("../../../docs/cli/cli.txt"),
                _ => unreachable!(),
            };
            println!("{wrong_command_str}{help}");

            if wrong_command.is_some() {
                Err(Error::CliError)
            } else {
                Ok(())
            }
        },
    }
}

/// This is the main entry point of the compiler.
/// It reads `src/lib.sdg` and starts compiling.
pub fn init_workers_and_compile(
    src_dir: String,
    output_path: StoreIrAt,
    emit: Option<Emit>,
    backend: Option<Backend>,
    profile: Profile,
    ir_dir: String,
    optimize_level: OptimizeLevel,
    custom_error_levels: &HashMap<u16, CustomErrorLevel>,
    dump_post_mir_log: bool,
    dump_timings_flag: bool,
    graceful_shutdown: u32,  // in milliseconds
    jobs: usize,
    color: ColorMode,
    incremental_compilation: bool,
    validate_token_spans: ValidateTokenSpans,
    verify_built_ins: bool,
    check_allocator: bool,
    debug_bytecode: bool,
    run: bool,
    quiet: bool,
) -> Result<(), Error> {
    let started_at = Instant::now();
    let mut errors = vec![];
    let mut warnings = vec![];
    let mut timings_log = HashMap::new();
    let channels = init_workers_and_channels(jobs);

    let result = compile(
        src_dir,
        output_path,
        emit,
        backend,
        profile,
        ir_dir.clone(),
        optimize_level,
        custom_error_levels,
        dump_post_mir_log,
        graceful_shutdown,
        incremental_compilation,
        validate_token_spans,
        verify_built_ins,
        &channels,
        &mut errors,
        &mut warnings,
        &mut timings_log,
    );

    let elapsed_ms = Instant::now().duration_since(started_at).as_millis();
    let dump_error_option = DumpErrorOption::from(color);

    apply_custom_error_levels(
        custom_error_levels,
        &mut errors,
        &mut warnings,
    );

    if !quiet {
        let e = sodigy_error::dump_errors(
            errors,
            warnings,
            &ir_dir,
            dump_error_option,
            Some(elapsed_ms as u64),
            true,  // show summary
        );

        eprintln!("{e}");
    }

    let mut all_worker_ids = Vec::with_capacity(channels.len());

    for channel in channels.iter() {
        let _ = channel.send(MessageToWorker::Kill);
        all_worker_ids.push(channel.worker_id);
    }

    for channel in channels.into_iter() {
        let worker_id = channel.worker_id;

        // Erroneous workers are already dead and their logs are already collected.
        // The other workers' logs are collected here.
        if let Some(log) = channel.join() {
            timings_log.insert(worker_id, log);
        }
    }

    if dump_timings_flag {
        dump_timings(all_worker_ids, &timings_log, &ir_dir)?;
    }

    // This is controlled by cfg, not cli.
    dump_inter_hir_log(&ir_dir)?;

    result?;

    if run {
        match backend {
            Some(Backend::Native) => todo!(),
            Some(Backend::Interpret) => interpret(
                StoreIrAt::IntermediateDir,
                check_allocator,
                debug_bytecode,
                &ir_dir,
                color,
                quiet,
            ),
            Some(Backend::MirInterpret) => todo!(),
            None => unreachable!(),
        }
    } else {
        Ok(())
    }
}

// TODO: parallel workers?
// TODO: log timings
fn compile_bytecode(
    bytecode_path: String,
    output_path: StoreIrAt,
    emit: Option<Emit>,
    backend: Option<Backend>,
    ir_dir: String,
    color: ColorMode,
    incremental_compilation: bool,
    check_allocator: bool,
    debug_bytecode: bool,
    run: bool,
    quiet: bool,
) -> Result<(), Error> {
    let bytes = read_bytes(&bytecode_path)?;
    init_ir_dir(&ir_dir, incremental_compilation)?;

    let object_file: ObjectFile = if is_binary_object_file(&bytes) {
        let bytes: Vec<u8> = Endec::decode(&bytes)?;
        ObjectFile::decode(&bytes)?
    } else {
        let file = FileId::register(&bytecode_path, "object-file", FileKind::ObjectFile, &ir_dir)?;
        match parse_object_file(&bytes, file, &ir_dir) {
            Ok(obj) => obj,
            Err(e) => {
                if !quiet {
                    let e = sodigy_error::dump_errors(
                        vec![e],  // errors
                        vec![],   // warnings
                        &ir_dir,
                        DumpErrorOption::from(color),
                        None,     // elapsed_ms
                        false,    // show_summary
                    );
                    eprintln!("{e}");
                }

                return Err(Error::CompileError);
            },
        }
    };

    if let Some(emit) = emit {
        let (code, errors, warnings) = sodigy_code_gen::lower(vec![object_file], vec![], vec![], emit, &ir_dir);
        let has_error = !errors.is_empty();

        if !quiet {
            let e = sodigy_error::dump_errors(errors, warnings, &ir_dir, DumpErrorOption::from(color), None, false);
            eprintln!("{e}");
        }

        if has_error {
            return Err(Error::CompileError);
        }

        match (output_path, emit) {
            (_, Emit::Nothing) => {},
            (StoreIrAt::File(f), Emit::Exe | Emit::ReadableBytecode | Emit::Rust) => {
                write_bytes(&f, &code, WriteMode::CreateOrTruncate)?;

                if emit == Emit::Exe && cfg!(unix) {
                    use std::fs;
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).map_err(|e| FileError::from_std(e, &f))?;
                }
            },
            (StoreIrAt::File(f), Emit::ExecutableBytecode) => {
                write_bytes(&f, &code.encode(), WriteMode::CreateOrTruncate)?;
            },
            (StoreIrAt::IntermediateDir, _) => {
                store_ir_if_has_to(
                    &code,
                    &StoreIrOption {
                        stage: Stage::CodeGen,
                        at: StoreIrAt::IntermediateDir,
                    },
                    Stage::CodeGen,
                    None,
                    &ir_dir,
                )?;
            },
        }

        if run {
            todo!()
        }

        Ok(())
    } else if run {
        todo!()
    } else {
        Ok(())
    }
}

// How it handles compile errors/warnings:
// 1. When a worker finishes a stage, the worker sends all the errors/warnings to the master.
//   - The worker doesn't discard the errors/warnings. Errors/warnings are never discarded.
//     Even endec keeps all the errors/warnings. Errors/warnings generated in inter-hir stage
//     are propagated to all the mir sessions, so there can be duplicate errors/warnings.
// 2. If the master receives an error, it immediately halts the compilation and dumps the errors/warnings.
//   - There can be duplicate errors/warnings, so the master is responsible for deduplication.

fn compile(
    src_dir: String,
    output_path: StoreIrAt,
    emit: Option<Emit>,
    backend: Option<Backend>,
    profile: Profile,
    ir_dir: String,
    optimize_level: OptimizeLevel,
    custom_error_levels: &HashMap<u16, CustomErrorLevel>,
    dump_post_mir_log_flag: bool,
    graceful_shutdown: u32,  // in milliseconds
    incremental_compilation: bool,
    validate_token_spans: ValidateTokenSpans,
    verify_built_ins: bool,
    workers: &[Channel],
    errors: &mut Vec<SodigyError>,
    warnings: &mut Vec<SodigyWarning>,
    timings_log: &mut HashMap<WorkerId, Vec<TimingsEntry>>,
) -> Result<(), Error> {
    let mut shutdown_countdown: Option<Instant> = None;
    let mut round_robin = 0;
    let mut modules: HashMap<ModulePath, ModuleCompileState> = HashMap::new();

    let lib_module_path = ModulePath::lib();
    let lib_file_path = match lib_module_path.get_file_path(&src_dir) {
        Ok(p) => p,
        Err(e) => {
            errors.push(SodigyError {
                kind: e.into(),
                spans: Span::Lib.simple_error(),
                note: None,
            });
            return Err(Error::CompileError);
        },
    };
    modules.insert(lib_module_path.clone(), ModuleCompileState {
        module_path: lib_module_path,
        file_path: lib_file_path,
        span: Span::Lib,
        compile_stage: Stage::Load,
        running: false,
    });
    init_ir_dir(&ir_dir, incremental_compilation)?;

    let (std_module_path, std_file_path) = sodigy_file::std_root();
    modules.insert(
        std_module_path.clone(),
        ModuleCompileState {
            module_path: std_module_path,
            file_path: std_file_path,
            span: Span::Std,
            compile_stage: Stage::Load,
            running: false,
        },
    );

    loop {
        // TODO: It has to immediately return if no worker's working.
        //       Naively checking `modules.all(|m| m.running)` isn't enough because
        //       an errorneous worker won't change its status and there can be
        //       multiple erroneous workers!
        if let Some(started_at) = &shutdown_countdown {
            if Instant::now().duration_since(*started_at).as_millis() >= graceful_shutdown as u128 {
                return Err(Error::CompileError);
            }
        }

        let mut every_hir_complete = true;
        let mut every_mir_complete = true;
        let mut every_bytecode_complete = true;

        for module in modules.values_mut() {
            if let (Stage::Load, false) = (module.compile_stage, module.running) {
                // An edge case:
                //    1. `PerFileIr { module: lib, stop_after: Hir }` found modules, and sent `AddModule` to master.
                //    2. The master already collected `AddModule`, so it reached this branch.
                //    3. `PerFileIr { module: lib, stop_after: Hir }` has failed, so the worker is dead.
                //       But `StageComplete` hasn't arrived yet.
                //    4. So, the master tries to send a message to a dead worker. We shouldn't do that.
                if let Err(_) = workers[round_robin % workers.len()].send(MessageToWorker::Run(
                    Command::PerFileIr {
                        input_file_path: module.file_path.clone(),
                        input_module_path: module.module_path.clone(),
                        profile: profile.clone(),
                        optimize_level,
                        intermediate_dir: ir_dir.clone(),
                        find_modules: true,
                        store_ir: Some(StoreIrOption {
                            stage: Stage::Hir,
                            at: StoreIrAt::IntermediateDir,
                        }),
                        dump_post_mir_log: dump_post_mir_log_flag,
                        stop_after: Stage::Hir,
                        validate_token_spans,
                    },
                )) {
                    every_hir_complete = false;
                    every_mir_complete = false;
                    every_bytecode_complete = false;
                    break;
                }

                round_robin += 1;
                module.compile_stage = Stage::Hir;
                module.running = true;
            }

            if (module.compile_stage, module.running) != (Stage::Hir, false) {
                every_hir_complete = false;
            }

            if (module.compile_stage, module.running) != (Stage::Mir, false) {
                every_mir_complete = false;
            }

            if (module.compile_stage, module.running) != (Stage::InsertRefCount, false) {
                every_bytecode_complete = false;
            }
        }

        if every_hir_complete {
            workers[round_robin % workers.len()].send(MessageToWorker::Run(
                Command::InterHir {
                    modules: modules.values().map(
                        |module| (module.module_path.clone(), module.span.clone())
                    ).collect(),
                    intermediate_dir: ir_dir.clone(),
                },
            ))?;
            round_robin += 1;

            for module in modules.values_mut() {
                module.compile_stage = Stage::InterHir;
                module.running = true;
            }
        }

        if every_mir_complete {
            workers[round_robin % workers.len()].send(MessageToWorker::Run(
                Command::InterMir {
                    modules: modules.values().map(
                        |module| (module.module_path.clone(), module.span.clone())
                    ).collect(),
                    intermediate_dir: ir_dir.clone(),
                    verify_built_ins,
                },
            ))?;
            round_robin += 1;

            for module in modules.values_mut() {
                module.compile_stage = Stage::InterMir;
                module.running = true;
            }
        }

        if every_bytecode_complete {
            let emit = match (emit, backend) {
                // The user explicitly requested what to emit.
                (Some(e), _) => e,
                (None, Some(Backend::Native)) => Emit::Exe,
                (None, Some(Backend::Interpret)) => Emit::ExecutableBytecode,
                (None, Some(Backend::MirInterpret)) => todo!(),
                (None, None) => Emit::Nothing,
            };

            workers[round_robin % workers.len()].send(MessageToWorker::Run(
                Command::CodeGen {
                    modules: modules.values().map(
                        |module| (module.module_path.clone(), module.span.clone())
                    ).collect(),
                    intermediate_dir: ir_dir.clone(),
                    emit,
                    output_path: output_path.clone(),
                },
            ))?;
            round_robin += 1;

            for module in modules.values_mut() {
                module.compile_stage = Stage::CodeGen;
                module.running = true;
            }
        }

        for worker in workers.iter() {
            match worker.try_recv() {
                Ok(msg) => match msg {
                    MessageToMain::AddModule { path, span } => {
                        if !modules.contains_key(&path) {
                            let file_path = match path.get_file_path(&src_dir) {
                                Ok(p) => p,
                                Err(e) => {
                                    errors.push(SodigyError {
                                        kind: e.into(),
                                        spans: span.simple_error(),
                                        note: None,
                                    });

                                    if shutdown_countdown.is_none() {
                                        shutdown_countdown = Some(Instant::now());
                                    }

                                    continue;
                                },
                            };
                            modules.insert(
                                path.clone(),
                                ModuleCompileState {
                                    module_path: path,
                                    file_path,
                                    span,
                                    compile_stage: Stage::Load,
                                    running: false,
                                },
                            );
                        }
                    },
                    MessageToMain::StageComplete {
                        module_path,
                        compile_stage,
                        errors: errors_,
                        warnings: warnings_,
                    } => {
                        errors.extend(errors_);
                        warnings.extend(warnings_);
                        *errors = sodigy_error::deduplicate(errors);
                        *warnings = sodigy_error::deduplicate(warnings);

                        if !errors.is_empty() || has_forbidden_warning(warnings, custom_error_levels) {
                            // There's only 1 worker, so graceful shutdown doesn't make sense!
                            if compile_stage == Stage::InterHir || compile_stage == Stage::InterMir {
                                return Err(Error::CompileError);
                            }

                            if shutdown_countdown.is_none() {
                                shutdown_countdown = Some(Instant::now());
                            }

                            continue;
                        }

                        match (compile_stage, module_path) {
                            (Stage::InterHir, None) => {
                                for worker in workers.iter() {
                                    worker.send(MessageToWorker::Run(
                                        Command::LoadInterHirSession { intermediate_dir: ir_dir.clone() },
                                    ))?;
                                }

                                for module in modules.values_mut() {
                                    module.compile_stage = Stage::InterHir;
                                    module.running = false;

                                    workers[round_robin % workers.len()].send(MessageToWorker::Run(
                                        Command::PerFileIr {
                                            input_file_path: module.file_path.clone(),
                                            input_module_path: module.module_path.clone(),
                                            profile: profile.clone(),
                                            optimize_level,
                                            intermediate_dir: ir_dir.clone(),
                                            find_modules: false,
                                            store_ir: Some(StoreIrOption {
                                                stage: Stage::Mir,
                                                at: StoreIrAt::IntermediateDir,
                                            }),
                                            dump_post_mir_log: dump_post_mir_log_flag,
                                            stop_after: Stage::Mir,
                                            validate_token_spans,
                                        },
                                    ))?;
                                    round_robin += 1;
                                }
                            },
                            (Stage::InterMir, None) => {
                                for worker in workers.iter() {
                                    worker.send(MessageToWorker::Run(
                                        Command::LoadMirGlobalContext { intermediate_dir: ir_dir.clone() },
                                    ))?;
                                }

                                for module in modules.values_mut() {
                                    module.compile_stage = Stage::InterMir;
                                    module.running = false;

                                    workers[round_robin % workers.len()].send(MessageToWorker::Run(
                                        Command::PerFileIr {
                                            input_file_path: module.file_path.clone(),
                                            input_module_path: module.module_path.clone(),
                                            profile: profile.clone(),
                                            optimize_level,
                                            intermediate_dir: ir_dir.clone(),
                                            find_modules: false,
                                            store_ir: Some(StoreIrOption {
                                                stage: Stage::InsertRefCount,
                                                at: StoreIrAt::IntermediateDir,
                                            }),
                                            dump_post_mir_log: dump_post_mir_log_flag,
                                            stop_after: Stage::InsertRefCount,
                                            validate_token_spans,
                                        },
                                    ))?;
                                    round_robin += 1;
                                }
                            },
                            // Everything is complete!
                            (Stage::CodeGen, None) => {
                                return Ok(());
                            },
                            (_, Some(module_path)) => {
                                match modules.get_mut(&module_path) {
                                    Some(module) => {
                                        module.compile_stage = compile_stage;
                                        module.running = false;
                                    },
                                    None => unreachable!(),
                                }
                            },
                            _ => unreachable!(),
                        }
                    },
                    MessageToMain::CompileError(errors_) => {
                        errors.extend(errors_);
                        *errors = sodigy_error::deduplicate(errors);

                        if shutdown_countdown.is_none() {
                            shutdown_countdown = Some(Instant::now());
                        }

                        continue;
                    },
                    MessageToMain::TimingsLog { worker_id, entries } => {
                        timings_log.insert(worker_id, entries);
                    },
                    MessageToMain::PostMirLog(matches) => {
                        dump_post_mir_log(&matches, &ir_dir)?;
                    },
                    MessageToMain::Error(e) => {
                        return Err(e);
                    },
                },
                Err(mpsc::TryRecvError::Empty) => {},
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(Error::MpscError);
                },
            }
        }
    }
}

fn interpret(
    exe: StoreIrAt,
    check_allocator: bool,
    debug_bytecode: bool,
    intermediate_dir: &str,
    color: ColorMode,
    quiet: bool,
) -> Result<(), Error> {
    let (exe_path, exe_bytes) = match exe {
        StoreIrAt::File(f) => (Some(f.to_string()), read_bytes(&f)?),
        StoreIrAt::IntermediateDir => (
            None,
            get_cached_ir(
                intermediate_dir,
                Stage::CodeGen,
                None,
            )?.ok_or(Error::IrCacheNotFound(Stage::CodeGen))?,
        ),
    };

    // `emit_irs_if_has_to` will encode `Vec<u8>` twice...
    let exe: ObjectFile = if is_binary_object_file(&exe_bytes) {
        let exe_bytes: Vec<u8> = Endec::decode(&exe_bytes)?;
        ObjectFile::decode(&exe_bytes)?
    } else {
        // If it's a readable object-file, it cannot be `StoreIrAt::IntermediateDir`... right?
        let file = FileId::register(&exe_path.unwrap(), "object-file", FileKind::ObjectFile, &intermediate_dir)?;
        match parse_object_file(&exe_bytes, file, &intermediate_dir) {
            Ok(exe) => exe,
            Err(e) => {
                if !quiet {
                    let e = sodigy_error::dump_errors(
                        vec![e],  // errors
                        vec![],   // warnings
                        &intermediate_dir,
                        DumpErrorOption::from(color),
                        None,     // elapsed_ms
                        false,    // show_summary
                    );
                    eprintln!("{e}");
                }

                return Err(Error::CompileError);
            },
        }
    };

    match sodigy_interpreter::interpret(&exe, check_allocator, debug_bytecode, intermediate_dir) {
        Ok(()) => Ok(()),
        Err(e) => Err(Error::RuntimeError(e)),
    }
}

pub fn init_project(name: &str) -> Result<(), FileError> {
    // TODO: make sure that `project_name` is a valid identifier

    if exists(name) {
        eprintln!("`{name}` already exists!");
        return Err(FileError {
            kind: FileErrorKind::AlreadyExists,
            given_path: Some(name.to_string()),
        });
    }

    create_dir(name)?;
    let src = join(name, "src")?;
    create_dir(&src)?;

    let lib = join(&src, "lib.sdg")?;
    write_string(&lib, "", WriteMode::CreateOrTruncate)?;

    let config = join(name, "sodigy.toml")?;
    write_string(
        &config,
        "# TODO",
        WriteMode::CreateOrTruncate,
    )?;
    Ok(())
}

fn init_ir_dir(
    intermediate_dir: &str,
    incremental_compilation: bool,
) -> Result<(), FileError> {
    let ir_dir = join(intermediate_dir, "irs")?;

    for dir in [
        join(intermediate_dir, "str")?,
        join(intermediate_dir, "num")?,
        join(intermediate_dir, "file_map")?,
    ] {
        if !exists(&dir) {
            create_dir_all(&dir)?;
        }
    }

    if !exists(&ir_dir) {
        create_dir_all(&ir_dir)?;
    }

    for stage in STAGES {
        let dir_path = &join(&ir_dir, &format!("{stage:?}").to_lowercase())?;

        // We have to reuse irs from previous compilations -> incremental compilation.
        // But we should not use Mirs from previous ones, because mirs are generated
        // after inter-hir.
        // TODO: We have to reuse everything if nothing's changed.
        if stage > Stage::Hir || !incremental_compilation {
            if exists(dir_path) {
                remove_dir_all(dir_path)?;
            }
        }

        if !exists(dir_path) {
            create_dir(dir_path)?;
        }
    }

    Ok(())
}

fn apply_custom_error_levels(
    custom_error_levels: &HashMap<u16, CustomErrorLevel>,
    errors: &mut Vec<SodigyError>,
    warnings: &mut Vec<SodigyWarning>,
) {
    let mut new_warnings = Vec::with_capacity(warnings.len());

    for warning in warnings.drain(..) {
        match ErrorLevel::from_error_kind(&warning.kind) {
            ErrorLevel::Error => unreachable!(),
            l @ (ErrorLevel::Warning | ErrorLevel::Lint) => match custom_error_levels.get(&warning.kind.index()) {
                Some(CustomErrorLevel::Forbid) => {
                    errors.push(warning);
                },
                Some(CustomErrorLevel::Warn) => {
                    new_warnings.push(warning);
                },
                Some(CustomErrorLevel::Allow) => {},
                None => match l {
                    ErrorLevel::Error => unreachable!(),
                    ErrorLevel::Warning => {
                        new_warnings.push(warning);
                    },
                    ErrorLevel::Lint => {},
                },
            },
        }
    }

    *warnings = new_warnings;
}

fn has_forbidden_warning(
    warnings: &[SodigyWarning],
    custom_error_levels: &HashMap<u16, CustomErrorLevel>,
) -> bool {
    for warning in warnings.iter() {
        match custom_error_levels.get(&warning.kind.index()) {
            Some(CustomErrorLevel::Forbid) => {
                return true;
            },
            _ => {},
        }
    }

    false
}

