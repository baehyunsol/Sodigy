use crate::check_filter;
use serde::{Deserialize, Serialize};
use sodigy_fs_api::{
    WriteMode,
    create_dir,
    create_dir_all,
    exists,
    join,
    join3,
    join4,
    parent,
    remove_dir_all,
    write_string,
};
use sodigy_subprocess::{self as subprocess, Output};
use std::time::Instant;

mod incremental;
mod sleep;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Scenario {
    pub name: String,
    pub description: Option<String>,
    pub elapsed_ms: u64,
    pub error: Option<String>,
}

pub struct ScenarioInfo {
    pub name: String,
    pub description: Option<String>,
}

pub fn run_cases(
    filter: Option<String>,
    root: &str,
    sodigy_path: &str,
) -> Vec<Scenario> {
    let mut result = vec![];
    let tmp_dirs = join3(root, "tests", "scenario-tmp").unwrap();
    let dump_output = filter.is_some();

    if exists(&tmp_dirs) {
        remove_dir_all(&tmp_dirs).unwrap();
    }

    create_dir(&tmp_dirs).unwrap();

    let samples: Vec<(ScenarioInfo, Box<fn(&str, &str, bool) -> Result<(), String>>)> = vec![
        (sleep::info(), Box::new(sleep::run)),
        (incremental::info(), Box::new(incremental::run)),
    ];

    for (info, run) in samples.into_iter() {
        if !check_filter(&filter, &info.name) {
            continue;
        }

        let started_at = Instant::now();
        let error = match run(root, sodigy_path, dump_output) {
            Ok(()) => None,
            Err(e) => Some(e),
        };
        let elapsed_ms = Instant::now().duration_since(started_at).as_millis() as u64;

        result.push(Scenario {
            name: info.name.to_string(),
            description: info.description.clone(),
            elapsed_ms,
            error,
        });
    }

    if exists(&tmp_dirs) {
        remove_dir_all(&tmp_dirs).unwrap();
    }

    result
}

pub struct Runner {
    pub tmp_dir: String,
    pub cwd: String,
    pub sodigy_path: String,
    pub dump_output: bool,
}

impl Runner {
    pub fn init(root: &str, sodigy_path: &str, dump_output: bool) -> Runner {
        let tmp_dir = join4(root, "tests", "scenario-tmp", &format!("{:09x}", rand::random::<u64>() & 0xfff_fff_fff)).unwrap();
        create_dir(&tmp_dir).unwrap();

        Runner {
            tmp_dir: tmp_dir.to_string(),
            cwd: tmp_dir.to_string(),
            sodigy_path: sodigy_path.to_string(),
            dump_output,
        }
    }

    pub fn run(&self, args: &[&str]) -> Result<Output, String> {
        if self.dump_output {
            println!("--- run `sodigy {}` ---", args.join(" "));
        }

        // TODO: make `check_nonzero_output` configurable
        subprocess::run(
            &self.sodigy_path,
            args,
            &self.cwd,
            30.0,
            self.dump_output,
            true,   // check_nonzero_output
        ).map_err(
            |e| format!("error while `runner.run({args:?})`: {e:?}")
        )
    }

    pub fn chdir(&mut self, dir: &str) -> Result<(), String> {
        if self.dump_output {
            println!("--- run `chdir {dir}` ---");
        }

        self.cwd = join(&self.cwd, dir).map_err(
            |e| format!("error while `runner.chdir({dir:?})`: {e:?}")
        )?;
        Ok(())
    }

    pub fn write_string(&self, path: &str, content: &str) -> Result<(), String> {
        let write_at = join(&self.cwd, path).map_err(
            |e| format!("error while `runner.write_string({path:?}, \"...\")`: {e:?}")
        )?;
        let parent = parent(&write_at).map_err(
            |e| format!("error while `runner.write_string({path:?}, \"...\")`: {e:?}")
        )?;

        if !exists(&parent) {
            create_dir_all(&parent).map_err(
                |e| format!("error while `runner.write_string({path:?}, \"...\")`: {e:?}")
            )?;
        }

        write_string(
            &write_at,
            content,
            WriteMode::CreateOrTruncate,
        ).map_err(
            |e| format!("error while `runner.write_string({path:?}, \"...\")`: {e:?}")
        )
    }

    pub fn clean(self) -> Result<(), String> {
        remove_dir_all(&self.tmp_dir).map_err(
            |e| format!("error while `runner.clean()`: {e:?}")
        )
    }
}

