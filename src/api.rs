use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};

use crate::{
    matcher::Matchmaker,
    pool::EnqueueError,
    types::{EnqueueRequest, ErrorResponse, HealthResponse, PlayerId},
};

#[derive(Clone)]
struct ApiState {
    matcher: Arc<Matchmaker>,
}

pub fn router(matcher: Arc<Matchmaker>) -> Router {
    Router::new()
        .route("/", get(health))
        .route("/health", get(health))
        .route("/enqueue", post(enqueue))
        .route("/players/:player_id", delete(cancel_player))
        .route("/metrics", get(metrics))
        .route("/matches/recent", get(recent_matches))
        .with_state(ApiState { matcher })
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "5v5-matchmaker",
    })
}

async fn enqueue(State(state): State<ApiState>, Json(request): Json<EnqueueRequest>) -> Response {
    match state.matcher.enqueue(request) {
        Ok(response) => (StatusCode::ACCEPTED, Json(response)).into_response(),
        Err(EnqueueError::DuplicatePlayer) => (
            StatusCode::CONFLICT,
            Json(ErrorResponse {
                error: "player is already queued".to_string(),
            }),
        )
            .into_response(),
    }
}

async fn cancel_player(State(state): State<ApiState>, Path(player_id): Path<PlayerId>) -> Response {
    let response = state.matcher.cancel(player_id);
    let status = if response.cancelled {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };

    (status, Json(response)).into_response()
}

async fn metrics(State(state): State<ApiState>) -> Response {
    Json(state.matcher.metrics()).into_response()
}

async fn recent_matches(State(state): State<ApiState>) -> Response {
    Json(state.matcher.recent_matches()).into_response()
}
