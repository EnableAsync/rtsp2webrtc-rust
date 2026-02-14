use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use tracing::{info, warn};
use webrtc::media::Sample;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;

use crate::config::{CameraConfig, IceServer};
use crate::rtsp;
use crate::webrtc_peer;

struct CameraStream {
    track: Arc<TrackLocalStaticSample>,
    peers: Arc<RwLock<Vec<Arc<RTCPeerConnection>>>>,
}

pub struct StreamManager {
    streams: HashMap<String, CameraStream>,
    ice_servers: Vec<IceServer>,
}

impl StreamManager {
    pub fn new(cameras: &[CameraConfig], ice_servers: Vec<IceServer>) -> Arc<RwLock<Self>> {
        let mut streams = HashMap::new();

        for cam in cameras {
            let track = webrtc_peer::create_video_track();
            streams.insert(
                cam.id.clone(),
                CameraStream {
                    track,
                    peers: Arc::new(RwLock::new(Vec::new())),
                },
            );
        }

        Arc::new(RwLock::new(Self {
            streams,
            ice_servers,
        }))
    }

    /// Start RTSP read loops for all cameras.
    pub async fn start_all(
        manager: &Arc<RwLock<Self>>,
        cameras: &[CameraConfig],
    ) {
        let mgr = manager.read().await;
        for cam in cameras {
            if let Some(stream) = mgr.streams.get(&cam.id) {
                let track = stream.track.clone();
                let url = cam.url.clone();
                let cam_id = cam.id.clone();

                let (tx, mut rx) = mpsc::channel::<rtsp::H264Frame>(60);

                // RTSP reader task
                tokio::spawn(async move {
                    rtsp::run_rtsp_loop(url, cam_id, tx).await;
                });

                // Frame writer task: write to shared track
                tokio::spawn(async move {
                    while let Some(frame) = rx.recv().await {
                        let duration = std::time::Duration::from_millis(33);
                        let sample = Sample {
                            data: frame.data,
                            duration,
                            ..Default::default()
                        };
                        if let Err(e) = track.write_sample(&sample).await {
                            warn!(error = %e, "write_sample failed");
                            break;
                        }
                    }
                });
            }
        }
    }

    pub fn camera_ids(&self) -> Vec<String> {
        self.streams.keys().cloned().collect()
    }

    pub fn ice_servers(&self) -> &[IceServer] {
        &self.ice_servers
    }

    pub async fn handle_offer(
        &self,
        camera_id: &str,
        offer: RTCSessionDescription,
    ) -> Result<RTCSessionDescription, crate::error::AppError> {
        let stream = self
            .streams
            .get(camera_id)
            .ok_or_else(|| crate::error::AppError::Config(format!("camera '{camera_id}' not found")))?;

        let (pc, answer) = webrtc_peer::create_peer_connection(
            offer,
            stream.track.clone(),
            &self.ice_servers,
        )
        .await?;

        let pc = Arc::new(pc);
        let peers = stream.peers.clone();

        // Add to peer list
        {
            let mut peers_w = peers.write().await;
            peers_w.push(pc.clone());
        }

        // Cleanup on disconnect
        let pc_weak = Arc::downgrade(&pc);
        let peers_cleanup = peers.clone();
        let cam_id = camera_id.to_string();

        pc.on_peer_connection_state_change(Box::new(move |state| {
            let pc_weak = pc_weak.clone();
            let peers_cleanup = peers_cleanup.clone();
            let cam_id = cam_id.clone();
            Box::pin(async move {
                match state {
                    RTCPeerConnectionState::Disconnected
                    | RTCPeerConnectionState::Failed
                    | RTCPeerConnectionState::Closed => {
                        info!(camera = %cam_id, ?state, "peer disconnected, cleaning up");
                        if let Some(pc) = pc_weak.upgrade() {
                            let _ = pc.close().await;
                            let mut peers_w = peers_cleanup.write().await;
                            peers_w.retain(|p| !Arc::ptr_eq(p, &pc));
                            info!(camera = %cam_id, remaining = peers_w.len(), "peer removed");
                        }
                    }
                    _ => {}
                }
            })
        }));

        Ok(answer)
    }
}
