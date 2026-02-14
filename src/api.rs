use std::sync::Arc;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;

use crate::config::IceServer;
use crate::stream_manager::StreamManager;

pub type SharedManager = Arc<RwLock<StreamManager>>;

#[derive(Serialize)]
struct CamerasResponse {
    cameras: Vec<String>,
    ice_servers: Vec<IceServer>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct OfferRequest {
    sdp: String,
    #[serde(rename = "type")]
    sdp_type: String,
}

#[derive(Serialize)]
struct AnswerResponse {
    sdp: String,
    #[serde(rename = "type")]
    sdp_type: String,
}

async fn list_cameras(
    State(manager): State<SharedManager>,
) -> Json<CamerasResponse> {
    let mgr = manager.read().await;
    Json(CamerasResponse {
        cameras: mgr.camera_ids(),
        ice_servers: mgr.ice_servers().to_vec(),
    })
}

async fn handle_offer(
    State(manager): State<SharedManager>,
    Path(camera_id): Path<String>,
    Json(body): Json<OfferRequest>,
) -> Result<Json<AnswerResponse>, (StatusCode, String)> {
    let offer = RTCSessionDescription::offer(body.sdp)
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("invalid offer: {e}")))?;

    let mgr = manager.read().await;
    let answer = mgr
        .handle_offer(&camera_id, offer)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(AnswerResponse {
        sdp: answer.sdp,
        sdp_type: "answer".to_string(),
    }))
}

async fn index() -> impl IntoResponse {
    axum::response::Html(include_str!("../static/index.html"))
}

pub fn router(manager: SharedManager) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/api/cameras", get(list_cameras))
        .route("/api/offer/{camera_id}", post(handle_offer))
        .with_state(manager)
}
