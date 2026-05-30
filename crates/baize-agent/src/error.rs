use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("{0}")]
    Message(String),

    #[error("LLM: {0}")]
    Llm(#[from] baize_llm::LlmError),

    #[error("recovery: {0}")]
    Core(#[from] baize_core::CoreError),

    #[error("I/O: {0}")]
    Io(#[from] baize_io::IoError),

    #[error("terminal I/O: {0}")]
    StdIo(#[from] std::io::Error),

    #[error("session ended")]
    SessionEnded,
}

pub type Result<T> = std::result::Result<T, AgentError>;
