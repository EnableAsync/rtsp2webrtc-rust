use std::sync::Arc;
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::{MediaEngine, MIME_TYPE_H264};
use webrtc::api::APIBuilder;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::interceptor::registry::Registry;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::rtp_transceiver::rtp_codec::RTCRtpCodecCapability;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;
use tracing::{info, warn, debug};

use crate::config::IceServer;

/// Create a new PeerConnection, add the shared video track, apply offer, return answer.
pub async fn create_peer_connection(
    offer: RTCSessionDescription,
    video_track: Arc<TrackLocalStaticSample>,
    ice_servers: &[IceServer],
) -> Result<(RTCPeerConnection, RTCSessionDescription), webrtc::Error> {
    let mut media_engine = MediaEngine::default();
    media_engine.register_default_codecs()?;

    let mut registry = Registry::new();
    registry = register_default_interceptors(registry, &mut media_engine)?;

    let api = APIBuilder::new()
        .with_media_engine(media_engine)
        .with_interceptor_registry(registry)
        .build();

    let rtc_ice_servers: Vec<RTCIceServer> = ice_servers
        .iter()
        .map(|s| {
            let server = RTCIceServer {
                urls: s.urls.clone(),
                username: s.username.clone().unwrap_or_default(),
                credential: s.credential.clone().unwrap_or_default(),
            };
            info!(urls = ?server.urls, username = %server.username, "ICE server configured");
            server
        })
        .collect();

    let config = RTCConfiguration {
        ice_servers: rtc_ice_servers,
        ..Default::default()
    };

    let pc = api.new_peer_connection(config).await?;

    // Log ICE candidate events
    pc.on_ice_candidate(Box::new(|candidate| {
        Box::pin(async move {
            if let Some(c) = candidate {
                info!(candidate = %c.to_json().unwrap().candidate, "ICE candidate gathered");
            }
        })
    }));

    // Log ICE connection state
    pc.on_ice_connection_state_change(Box::new(|state| {
        Box::pin(async move {
            info!(?state, "ICE connection state changed");
        })
    }));

    // Log peer connection state
    pc.on_peer_connection_state_change(Box::new(|state| {
        Box::pin(async move {
            info!(?state, "peer connection state changed");
        })
    }));

    // Setup ICE gathering completion signal BEFORE setting local description
    let (ice_done_tx, ice_done_rx) = tokio::sync::oneshot::channel::<()>();
    let ice_done_tx = Arc::new(tokio::sync::Mutex::new(Some(ice_done_tx)));

    pc.on_ice_gathering_state_change(Box::new(move |state| {
        let ice_done_tx = ice_done_tx.clone();
        Box::pin(async move {
            info!(?state, "ICE gathering state changed");
            if state == webrtc::ice_transport::ice_gatherer_state::RTCIceGathererState::Complete {
                if let Some(tx) = ice_done_tx.lock().await.take() {
                    let _ = tx.send(());
                }
            }
        })
    }));

    // Add video track
    let rtp_sender = pc
        .add_track(video_track as Arc<dyn webrtc::track::track_local::TrackLocal + Send + Sync>)
        .await?;

    // Drain RTCP
    tokio::spawn(async move {
        let mut buf = vec![0u8; 1500];
        while rtp_sender.read(&mut buf).await.is_ok() {}
    });

    // Set remote description (offer)
    pc.set_remote_description(offer).await?;

    // Create answer
    let answer = pc.create_answer(None).await?;

    // Set local description - this triggers ICE gathering
    pc.set_local_description(answer).await?;

    debug!("waiting for ICE gathering to complete (up to 10s)");

    // Wait for ICE gathering (increased timeout for TURN relay allocation)
    match tokio::time::timeout(std::time::Duration::from_secs(10), ice_done_rx).await {
        Ok(Ok(())) => info!("ICE gathering completed"),
        Ok(Err(_)) => warn!("ICE gathering signal dropped"),
        Err(_) => warn!("ICE gathering timed out after 10s"),
    }

    let local_desc = pc
        .local_description()
        .await
        .ok_or(webrtc::Error::ErrCertificateExpired)?;

    // Log candidate summary
    let sdp = &local_desc.sdp;
    let relay_count = sdp.matches("typ relay").count();
    let srflx_count = sdp.matches("typ srflx").count();
    let host_count = sdp.matches("typ host").count();
    info!(host = host_count, srflx = srflx_count, relay = relay_count, "ICE candidates summary");

    if relay_count == 0 {
        warn!("no relay candidates! TURN server may be unreachable or misconfigured");
    }

    Ok((pc, local_desc))
}

/// Create a shared H.264 video track.
pub fn create_video_track() -> Arc<TrackLocalStaticSample> {
    Arc::new(TrackLocalStaticSample::new(
        RTCRtpCodecCapability {
            mime_type: MIME_TYPE_H264.to_string(),
            ..Default::default()
        },
        "video".to_string(),
        "rtsp2webrtc".to_string(),
    ))
}
