use crate::{Error, Session, SessionId};
use flate2::Compression;
use flate2::read::{GzDecoder, GzEncoder};
use sodigy_fs_api::{
    WriteMode,
    basename,
    create_dir_all,
    exists,
    file_name,
    join,
    join3,
    read_bytes,
    read_dir,
    remove_dir_all,
    write_bytes,
    write_string,
};
use sodigy_subprocess::{self as subprocess, SubprocessError};
use std::collections::HashSet;
use std::io::Read;
use std::str::FromStr;
use std::thread::sleep;
use std::time::Duration;

pub struct Backend {
    sodigy_bin: String,
    session_dir: String,
    project_dir: String,
    timeout: f32,  // seconds
    completed_session: HashSet<SessionId>,
}

impl Backend {
    pub fn new(
        sodigy_bin: String,
        session_dir: String,
        project_dir: String,
        timeout: f32,
    ) -> Result<Backend, Error> {
        if exists(&session_dir) {
            remove_dir_all(&session_dir)?;
        }

        if exists(&project_dir) {
            remove_dir_all(&project_dir)?;
        }

        create_dir_all(&session_dir)?;
        create_dir_all(&project_dir)?;
        subprocess::run(
            &sodigy_bin,
            &["new", "tmp"],
            &project_dir,
            timeout,
            false,
            true,
        )?;

        Ok(Backend {
            sodigy_bin,
            session_dir,
            project_dir,
            timeout,
            completed_session: HashSet::new(),
        })
    }

    // TODO: the return type has to be `Result<!, Error>`
    pub fn run(&mut self) -> Result<(), Error> {
        loop {
            if self.run_single()? {
                continue;
            }

            println!("sleeping...");
            sleep(Duration::from_millis(500));
        }
    }

    // It returns `Ok(true)` if it ran any session.
    fn run_single(&mut self) -> Result<bool, Error> {
        for prefix in read_dir(&self.session_dir, true)? {
            let session_dir = join(&self.session_dir, &basename(&prefix)?)?;

            for session_at in read_dir(&session_dir, true)? {
                let session_id = match SessionId::from_str(&file_name(&session_at)?) {
                    Ok(id) => id,
                    Err(_) => continue,
                };

                if self.completed_session.contains(&session_id) {
                    continue;
                }

                println!("running session: {session_id}");
                let session_bytes = read_bytes(&session_at)?;
                let mut decompressed = vec![];
                let mut gz = GzDecoder::new(&session_bytes[..]);
                gz.read_to_end(&mut decompressed)?;
                let mut session: Session = serde_json::from_slice(&decompressed)?;

                if let Err(e) = self.run_session(&mut session) {
                    session.error = Some(format!("{e:?}"));
                    session.complete = true;
                }

                let json = serde_json::to_vec(&session)?;
                let mut compressed = vec![];
                let mut gz = GzEncoder::new(&json[..], Compression::best());
                gz.read_to_end(&mut compressed)?;
                write_bytes(&session_at, &compressed, WriteMode::Atomic)?;
                self.completed_session.insert(session_id);

                return Ok(true);
            }
        }

        Ok(false)
    }

    fn run_session(&self, session: &mut Session) -> Result<(), Error> {
        let project_dir = join(&self.project_dir, "tmp")?;
        write_string(
            &join3(&project_dir, "src", "lib.sdg")?,
            &session.code,
            WriteMode::CreateOrTruncate,
        )?;

        let optimization_flag = if session.optimize {
            "--release"
        } else {
            "--"
        };

        // let's hope the incremental compilation saves some time...
        let compile_result = match subprocess::run(
            &self.sodigy_bin,
            &["build", "--emit=bytecode-exe", "-o=bytecode-exe", "--color=never", optimization_flag],
            &project_dir,
            self.timeout,
            false,
            false,
        ) {
            Ok(result) => {
                session.compile_pass = Some(result.success());
                result
            },
            Err(SubprocessError::Timeout) => {
                session.compile_timeout = Some(true);
                return Err(SubprocessError::Timeout.into());
            },
            Err(e) => {
                session.compile_pass = Some(false);
                return Err(e.into());
            },
        };
        session.compile_timeout = Some(false);
        session.compile_result = Some(compile_result.into());

        if let Some(false) = session.compile_pass {
            session.complete = true;
            return Ok(());
        }

        subprocess::run(
            &self.sodigy_bin,
            &["build", "--emit=bytecode-json", "-o=bytecode-json", optimization_flag],
            &project_dir,
            self.timeout,
            false,
            true,
        )?;
        let bytecode_json = read_bytes(&join(&project_dir, "bytecode-json")?)?;
        let bytecode_json = serde_json::from_slice(&bytecode_json)?;
        session.bytecode = Some(bytecode_json);

        let run_result = match subprocess::run(
            &self.sodigy_bin,
            &["interpret", "bytecode-exe"],
            &project_dir,
            self.timeout,
            false,
            true,
        ) {
            Ok(result) => result,
            Err(SubprocessError::Timeout) => {
                session.run_timeout = Some(true);
                return Err(SubprocessError::Timeout.into());
            },
            Err(e) => return Err(e.into()),
        };
        session.run_timeout = Some(false);
        session.run_result = Some(run_result.into());

        subprocess::run(
            &self.sodigy_bin,
            &["build", "--emit=rust-json", "-o=rust-json", optimization_flag],
            &project_dir,
            self.timeout,
            false,
            true,
        )?;
        let rust_json = read_bytes(&join(&project_dir, "rust-json")?)?;
        let rust_json = serde_json::from_slice(&rust_json)?;
        session.rust = Some(rust_json);
        session.complete = true;
        Ok(())
    }
}

