//! Typed service errors and their JSON wire form.
//!
//! Status mapping: malformed or out-of-world coordinates are 400, absent
//! routes, tiles and layer files are 404, oversized tactical requests are
//! 413, inconsistent tactical layouts are 422, world-derived tactical blocks
//! are 501 until their source exists (and switched-off features are 501),
//! a full background queue is 503 `busy`, and everything else is 500.

use crate::tactical::block::BlockError;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Every failure the service reports.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// The request is malformed: unparsable path or query values.
    #[error("{0}")]
    BadRequest(String),
    /// A coordinate lies outside the world.
    #[error("{0}")]
    OutOfRange(String),
    /// The requested resource does not exist.
    #[error("{0}")]
    NotFound(String),
    /// The stored world could not supply a layer.
    #[error(transparent)]
    Load(#[from] tektomancer_core::LoadError),
    /// A render or export failed.
    #[error(transparent)]
    Export(#[from] tektomancer::ExportError),
    /// The fine terrain file failed after validation.
    #[error("fine terrain: {0}")]
    Terrain(#[from] tektomancer_core::TerrainFileError),
    /// A request body, its contents or a requested render exceed a documented limit.
    #[error("payload too large: {0}")]
    PayloadTooLarge(String),
    /// The NPC generator refused its inputs.
    #[error(transparent)]
    Npc(#[from] tektomancer_npc::NpcError),
    /// A configured memory or size limit refused the work.
    #[error("resource limit: {0}")]
    ResourceLimit(String),
    /// Image decoding or encoding failed.
    #[error("image: {0}")]
    Image(String),
    /// The request body is not in the media type the route accepts.
    #[error("unsupported media type: {0}")]
    UnsupportedMediaType(String),
    /// A tactical layout is inconsistent with itself or the loaded library.
    #[error("invalid layout: {0}")]
    InvalidLayout(String),
    /// The tactical library failed to load or a render failed.
    #[error("tactical: {0}")]
    Tactical(#[from] tektomancer_tactical::TacticalError),
    /// A block source could not supply a world-derived tactical block.
    #[error(transparent)]
    Block(#[from] BlockError),
    /// The `--sheet-mapping` file was refused at startup, or could not
    /// reshape an NPC (logic/16 §api-sheet-mapping).
    #[error("sheet mapping: {0}")]
    SheetMapping(String),
    /// A bounded background queue is full; retry later (503 `busy`).
    #[error("busy: {0}")]
    Busy(String),
    /// A feature switched off by configuration, for example
    /// `--bake-workers 0` (501 `not_implemented`).
    #[error("disabled: {0}")]
    Disabled(String),
    /// An invariant broke inside the service.
    #[error("internal: {0}")]
    Internal(String),
}

/// JSON body of every error response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS, JsonSchema)]
pub struct ApiError {
    /// The error details.
    pub error: ApiErrorBody,
}

/// The 501 body of a feature whose source crate does not exist yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS, JsonSchema)]
pub struct NotYetError {
    /// The error details; `code` is `not_implemented`.
    pub error: ApiErrorBody,
    /// Crate planned to provide the feature, for example `tektomancer-refine`.
    pub planned_source: String,
}

/// Machine-readable code, HTTP status and human message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
pub struct ApiErrorBody {
    /// Stable code: `bad_request`, `out_of_range`, `not_found`, `no_block`, `payload_too_large`,
    /// `unsupported_media_type`, `invalid_layout`, `unsatisfiable`, `resource_limit`,
    /// `not_implemented`, `busy` or `internal`.
    pub code: String,
    /// HTTP status repeated in the body.
    pub status: u16,
    /// Human-readable detail; not stable.
    pub message: String,
}

fn missing_file(error: &tektomancer_core::LoadError) -> bool {
    use tektomancer_core::{FormatError, LoadError};
    match error {
        LoadError::ManifestMissing { .. } => true,
        LoadError::Corrupt {
            source: FormatError::Io { source, .. },
        } => source.kind() == std::io::ErrorKind::NotFound,
        _ => false,
    }
}

impl ServerError {
    /// HTTP status and stable code.
    #[must_use]
    pub fn classify(&self) -> (StatusCode, &'static str) {
        match self {
            Self::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            Self::OutOfRange(_) | Self::Load(tektomancer_core::LoadError::OutOfRange { .. }) => {
                (StatusCode::BAD_REQUEST, "out_of_range")
            }
            Self::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            Self::Load(e) if missing_file(e) => (StatusCode::NOT_FOUND, "not_found"),
            Self::PayloadTooLarge(_) => (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
            Self::Npc(tektomancer_npc::NpcError::UnknownNpc(_)) => {
                (StatusCode::NOT_FOUND, "not_found")
            }
            Self::Npc(tektomancer_npc::NpcError::Data(_)) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
            Self::Npc(tektomancer_npc::NpcError::Unsatisfiable(_)) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "unsatisfiable")
            }
            Self::Npc(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            Self::ResourceLimit(_) => (StatusCode::INTERNAL_SERVER_ERROR, "resource_limit"),
            Self::UnsupportedMediaType(_) => {
                (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type")
            }
            Self::InvalidLayout(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_layout"),
            Self::SheetMapping(_) => (StatusCode::INTERNAL_SERVER_ERROR, "sheet_mapping"),
            Self::Block(BlockError::NotYet { .. }) => {
                (StatusCode::NOT_IMPLEMENTED, "not_implemented")
            }
            // logic/16 §api-errors: a cell with no land square.
            Self::Block(BlockError::NoBlock { .. }) => (StatusCode::NOT_FOUND, "no_block"),
            Self::Block(BlockError::Window(_)) => (StatusCode::BAD_REQUEST, "bad_request"),
            Self::Busy(_) => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
            Self::Disabled(_) => (StatusCode::NOT_IMPLEMENTED, "not_implemented"),
            _ => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }

    /// The wire body for this error.
    #[must_use]
    pub fn body(&self) -> ApiError {
        let (status, code) = self.classify();
        ApiError {
            error: ApiErrorBody {
                code: code.to_owned(),
                status: status.as_u16(),
                message: redact_paths(&self.to_string()),
            },
        }
    }
}

/// Characters that end a path token in an error message.
const fn delimits(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';'
        )
}

/// Whether a token is an absolute filesystem path (`/…`, `~/…`, `C:\…`).
fn absolute(token: &str) -> bool {
    let b = token.as_bytes();
    token.starts_with('/')
        || token.starts_with("~/")
        || (b.len() > 2
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && matches!(b[2], b'\\' | b'/'))
}

/// Replaces every absolute path in `message` by `…/` and its last
/// component, so error bodies name the file without disclosing where the
/// server keeps its worlds (review round 1 #15). The full message goes to
/// the server log.
#[must_use]
pub fn redact_paths(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut token = String::new();
    let flush = |token: &mut String, out: &mut String| {
        let core = token.trim_end_matches([':', '.']);
        if absolute(core) {
            let tail = &token[core.len()..];
            let last = core
                .rsplit(['/', '\\'])
                .find(|p| !p.is_empty())
                .unwrap_or("");
            out.push_str("…/");
            out.push_str(last);
            out.push_str(tail);
        } else {
            out.push_str(token);
        }
        token.clear();
    };
    for c in message.chars() {
        if delimits(c) {
            flush(&mut token, &mut out);
            out.push(c);
        } else {
            token.push(c);
        }
    }
    flush(&mut token, &mut out);
    out
}

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        let (status, _) = self.classify();
        if status.is_server_error() {
            // The body is redacted; the log keeps the full detail.
            eprintln!("tektomancer-server: {status} {self}");
        }
        if let Self::Block(BlockError::NotYet { planned_source }) = &self {
            let body = NotYetError {
                error: self.body().error,
                planned_source: planned_source.clone(),
            };
            return (status, Json(body)).into_response();
        }
        (status, Json(self.body())).into_response()
    }
}

/// Shorthand for service results.
pub type ServerResult<T> = Result<T, ServerError>;

/// Locks a mutex, reporting poisoning as an internal error instead of panicking.
///
/// # Errors
/// [`ServerError::Internal`] when a previous holder panicked.
pub fn lock<T>(m: &std::sync::Mutex<T>) -> ServerResult<std::sync::MutexGuard<'_, T>> {
    m.lock()
        .map_err(|_| ServerError::Internal("cache lock poisoned".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind::{self, NotFound, Other, PermissionDenied};
    use tektomancer_core::{FormatError, LoadError};

    fn unreadable(path: &str, kind: ErrorKind) -> ServerError {
        let (path, source) = (path.into(), kind.into());
        let source = FormatError::Io { path, source };
        ServerError::Load(LoadError::Corrupt { source })
    }

    /// The refusals no request of the integration tests meets.
    #[test]
    fn failures_have_documented_statuses() {
        use {BlockError as B, ServerError as E};
        let x = || String::from("x");
        let outside = LoadError::OutOfRange {
            what: "area",
            x: 9,
            y: 0,
            max_x: 1,
            max_y: 3,
        };
        for (error, status, code) in [
            (E::Load(outside), 400, "out_of_range"),
            (unreadable("x", NotFound), 404, "not_found"),
            (unreadable("x", PermissionDenied), 500, "internal"),
            (
                E::Npc(tektomancer_npc::NpcError::Data(x())),
                500,
                "internal",
            ),
            (E::Block(B::Window(x())), 400, "bad_request"),
            (E::Block(B::Failed(x())), 500, "internal"),
            (E::ResourceLimit(x()), 500, "resource_limit"),
            (E::SheetMapping(x()), 500, "sheet_mapping"),
            (E::Image(x()), 500, "internal"),
        ] {
            let body = error.body().error;
            assert_eq!((body.status, &*body.code), (status, code), "{error}");
        }
    }

    /// A body names a file, never where the server keeps its worlds.
    #[test]
    fn error_bodies_hide_absolute_paths() {
        let error = unreadable("/home/me/w/areas/1_2/cells.bin", Other);
        assert!(error.to_string().contains("/home/me/w"));
        let shown = error.body().error.message;
        assert!(shown.contains("…/cells.bin") && !shown.contains("home"));
        for (raw, shown) in [
            ("open \"/srv/a.json\": no", "open \"…/a.json\": no"),
            ("read /a/b/c.bin: gone.", "read …/c.bin: gone."),
            ("at C:\\worlds\\x\\fine.bin (x)", "at …/fine.bin (x)"),
            ("cell 3/4 and ratio 1/2", "cell 3/4 and ratio 1/2"),
            ("~/w/x.bin", "…/x.bin"),
        ] {
            assert_eq!(redact_paths(raw), shown);
        }
    }
}
