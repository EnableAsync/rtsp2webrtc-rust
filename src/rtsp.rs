use bytes::Bytes;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{error, info, warn};
use url::Url;

use crate::convert;

#[allow(dead_code)]
pub struct H264Frame {
    pub data: Bytes,
    pub is_idr: bool,
}

/// Run RTSP read loop with auto-reconnect. Sends Annex B frames to `tx`.
pub async fn run_rtsp_loop(
    rtsp_url: String,
    camera_id: String,
    tx: mpsc::Sender<H264Frame>,
) {
    loop {
        info!(camera = %camera_id, "connecting to RTSP");
        match run_rtsp_session(&rtsp_url, &camera_id, &tx).await {
            Ok(()) => {
                warn!(camera = %camera_id, "RTSP session ended normally");
            }
            Err(e) => {
                error!(camera = %camera_id, error = %e, "RTSP session error");
            }
        }
        if tx.is_closed() {
            info!(camera = %camera_id, "channel closed, stopping RTSP loop");
            return;
        }
        info!(camera = %camera_id, "reconnecting in 5s");
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}

fn extract_sps_pps(session: &retina::client::Demuxed, video_idx: usize) -> Vec<Vec<u8>> {
    let stream = &session.streams()[video_idx];
    if let Some(retina::codec::ParametersRef::Video(vp)) = stream.parameters() {
        match vp.codec_params() {
            retina::codec::VideoParametersCodec::H264 { sps, pps } => {
                let mut sps_nalu = vec![0x00, 0x00, 0x00, 0x01];
                sps_nalu.extend_from_slice(sps);
                let mut pps_nalu = vec![0x00, 0x00, 0x00, 0x01];
                pps_nalu.extend_from_slice(pps);
                vec![sps_nalu, pps_nalu]
            }
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    }
}

async fn run_rtsp_session(
    rtsp_url: &str,
    camera_id: &str,
    tx: &mpsc::Sender<H264Frame>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let parsed_url = Url::parse(rtsp_url)?;
    let session_group = Arc::new(retina::client::SessionGroup::default());
    let mut session = retina::client::Session::describe(
        parsed_url,
        retina::client::SessionOptions::default()
            .session_group(session_group),
    )
    .await?;

    // Find video stream index
    let video_idx = session
        .streams()
        .iter()
        .position(|s| s.media() == "video" && s.encoding_name() == "h264")
        .ok_or("no H.264 video stream found")?;

    session
        .setup(video_idx, retina::client::SetupOptions::default().transport(
            retina::client::Transport::Tcp(Default::default()),
        ))
        .await?;

    let mut session = session
        .play(retina::client::PlayOptions::default())
        .await?
        .demuxed()?;

    // Get initial SPS/PPS
    let mut sps_pps = extract_sps_pps(&session, video_idx);
    if !sps_pps.is_empty() {
        info!(camera = %camera_id, count = sps_pps.len(), "initial SPS/PPS");
    }

    info!(camera = %camera_id, "RTSP session started");

    loop {
        let item = match tokio::time::timeout(
            std::time::Duration::from_secs(10),
            futures_util::StreamExt::next(&mut session),
        )
        .await
        {
            Ok(Some(Ok(item))) => item,
            Ok(Some(Err(e))) => return Err(e.into()),
            Ok(None) => return Ok(()),
            Err(_) => return Err("RTSP read timeout".into()),
        };

        match item {
            retina::codec::CodecItem::VideoFrame(frame) => {
                // Update SPS/PPS if parameters changed
                if frame.has_new_parameters() {
                    sps_pps = extract_sps_pps(&session, video_idx);
                    info!(camera = %camera_id, count = sps_pps.len(), "updated SPS/PPS");
                }

                let is_idr = frame.is_random_access_point();
                let avcc_data = frame.data();
                let annex_b = convert::avcc_to_annex_b(avcc_data, &sps_pps, is_idr);

                if annex_b.is_empty() {
                    continue;
                }

                let h264_frame = H264Frame {
                    data: Bytes::from(annex_b),
                    is_idr,
                };

                if tx.send(h264_frame).await.is_err() {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
}
