use serde::{Serialize, Serializer};

/// The one error type every command returns. It serialises to `{ code, message }`
/// so the frontend can branch on `code` and show `message` to the user.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0} was not found")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// Keychain failures carry a full user-facing sentence (see core/secrets.rs).
    #[error("{0}")]
    Secret(String),
    #[error("{0}")]
    External(String),
    /// Only a fresh sign-in can fix this (a provider rejected the saved
    /// token, or it is missing). Shown and coded like `External`.
    #[error("{0}")]
    Reauth(String),
    #[error("{0}")]
    Internal(String),
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Invalid(_) => "invalid",
            AppError::NotFound(_) => "not_found",
            AppError::Conflict(_) => "conflict",
            AppError::Db(_) => "db",
            AppError::Io(_) => "io",
            AppError::Http(_) => "http",
            AppError::Json(_) => "json",
            AppError::Secret(_) => "secret",
            AppError::External(_) | AppError::Reauth(_) => "external",
            AppError::Internal(_) => "internal",
        }
    }

    pub fn invalid(msg: impl Into<String>) -> Self {
        AppError::Invalid(msg.into())
    }

    pub fn not_found(what: impl Into<String>) -> Self {
        AppError::NotFound(what.into())
    }

    pub fn needs_reauth(&self) -> bool {
        matches!(self, AppError::Reauth(_))
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("AppError", 2)?;
        st.serialize_field("code", self.code())?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}

impl From<tokio::task::JoinError> for AppError {
    fn from(e: tokio::task::JoinError) -> Self {
        AppError::Internal(e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// The `{ code, message }` shape `AppError` serialises to, for the generated
/// TypeScript bindings.
#[derive(Serialize, specta::Type)]
#[serde(rename = "AppError")]
#[allow(dead_code)]
struct AppErrorShape {
    code: String,
    message: String,
}

impl specta::Type for AppError {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        <AppErrorShape as specta::Type>::definition(types)
    }
}
