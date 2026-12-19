// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Error types and HTTP response mapping for the Control Center API.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use thiserror::Error;

/// Error returned by Control Center operations.
#[derive(Debug, Error)]
pub enum ControlError {
    /// Invalid user input or rejected configuration.
    #[error("{0}")]
    BadRequest(String),

    /// Requested resource (config file or node id) was not found.
    #[error("{0}")]
    NotFound(String),

    /// Operation conflicts with current state (e.g. deleting a running node).
    #[error("{0}")]
    Conflict(String),

    /// Underlying I/O or subprocess error.
    #[error("{0}")]
    Internal(String),
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
}

impl IntoResponse for ControlError {
    fn into_response(self) -> Response {
        let status = match &self {
            ControlError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ControlError::NotFound(_) => StatusCode::NOT_FOUND,
            ControlError::Conflict(_) => StatusCode::CONFLICT,
            ControlError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let body = ErrorBody {
            error: self.to_string(),
        };
        (status, Json(body)).into_response()
    }
}
