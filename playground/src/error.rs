use sodigy_fs_api::FileError;
use sodigy_subprocess::SubprocessError;

#[derive(Debug)]
pub enum Error {
    FileError(FileError),
    IoError(std::io::Error),
    SerdeJsonError(serde_json::Error),
    SubprocessError(SubprocessError),
}

impl From<FileError> for Error {
    fn from(e: FileError) -> Error {
        Error::FileError(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        Error::IoError(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Error {
        Error::SerdeJsonError(e)
    }
}

impl From<SubprocessError> for Error {
    fn from(e: SubprocessError) -> Error {
        Error::SubprocessError(e)
    }
}

