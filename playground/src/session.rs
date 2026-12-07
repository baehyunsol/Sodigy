use serde::{Deserialize, Serialize};
use sodigy_utils::hash;
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct SessionId(u64);

impl SessionId {
    pub fn from_input(code: &str, optimize: bool) -> Self {
        let buffer = format!("{code:?}\n{optimize:?}");
        let h = (hash(buffer.as_bytes()) & 0xffff_ffff_ffff_ffff) as u64;
        SessionId(h)
    }
}

impl FromStr for SessionId {
    type Err = ();

    fn from_str(s: &str) -> Result<SessionId, ()> {
        match u64::from_str_radix(s, 16) {
            Ok(id) => Ok(SessionId(id)),
            Err(_) => Err(()),
        }
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> Result<(), fmt::Error> {
        write!(fmt, "{:016x}", self.0)
    }
}

// Frontend takes inputs (currently `code` and `optimize`) from the user.
// Frontend can create `id` from the input. If a session with the id already
// exists, it waits for the outputs to be generated. Otherwise, it will
// create a file for the session and wait for the output.
//
// Backend iterates the session files and creates outputs.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Session {
    // hash of inputs (currently `code` and `optimize`)
    pub id: SessionId,

    code: String,
    optimize: bool,

    // miscellaneous errors (e.g. timeout)
    pub error: Option<String>,

    pub compile_pass: Option<bool>,
    pub compile_result: Option<Output>,
    pub run_result: Option<Output>,
    pub bytecode: Option<Vec<ItemDump>>,
    pub rust: Option<Vec<ItemDump>>,
}

impl Session {
    pub fn new(code: String, optimize: bool) -> Session {
        Session {
            id: SessionId::from_input(&code, optimize),
            code,
            optimize,
            error: None,
            compile_pass: None,
            compile_result: None,
            run_result: None,
            bytecode: None,
            rust: None,
        }
    }
}

// It's like `sodigy_subprocess::Output`, but it implements serde.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Output {
    status: Option<i32>,
    stdout: String,
    stderr: String,
    elapsed_ms: u64,
}

impl From<sodigy_subprocess::Output> for Output {
    fn from(o: sodigy_subprocess::Output) -> Output {
        Output {
            status: o.code(),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
            elapsed_ms: o.elapsed_ms,
        }
    }
}

// You can get this from `sodigy build --emit=*-json`
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ItemDump {
    id: String,
    keyword_span: Option<SpanJson>,
    name_span: Option<SpanJson>,
    dump: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SpanJson {
    file: String,
    start: usize,
    length: usize,
}

