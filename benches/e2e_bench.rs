use criterion::{criterion_group, criterion_main, Criterion};
use std::time::Duration;

fn bench_peer_connection(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();

    let mut group = c.benchmark_group("webrtc");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(30));

    group.bench_function("create_peer_connection", |b| {
        b.to_async(&rt).iter(|| async {
            let ice_servers = vec![rtsp2webrtc::config::IceServer {
                urls: vec!["stun:stun.l.google.com:19302".to_string()],
                username: None,
                credential: None,
            }];

            let track = rtsp2webrtc::webrtc_peer::create_video_track();

            // Create a minimal offer SDP
            use webrtc::api::media_engine::MediaEngine;
            use webrtc::api::APIBuilder;
            use webrtc::api::interceptor_registry::register_default_interceptors;
            use webrtc::interceptor::registry::Registry;
            use webrtc::peer_connection::configuration::RTCConfiguration;

            let mut me = MediaEngine::default();
            me.register_default_codecs().unwrap();
            let mut reg = Registry::new();
            reg = register_default_interceptors(reg, &mut me).unwrap();
            let api = APIBuilder::new()
                .with_media_engine(me)
                .with_interceptor_registry(reg)
                .build();

            let browser_pc = api
                .new_peer_connection(RTCConfiguration::default())
                .await
                .unwrap();

            browser_pc
                .add_transceiver_from_kind(
                    webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Video,
                    None,
                )
                .await
                .unwrap();

            let offer = browser_pc.create_offer(None).await.unwrap();
            browser_pc.set_local_description(offer.clone()).await.unwrap();

            // Measure server-side peer creation
            let (pc, _answer) = rtsp2webrtc::webrtc_peer::create_peer_connection(
                offer,
                track,
                &ice_servers,
            )
            .await
            .unwrap();

            pc.close().await.unwrap();
            browser_pc.close().await.unwrap();
        });
    });

    group.finish();
}

fn bench_frame_throughput(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();

    let mut group = c.benchmark_group("frame_pipeline");
    group.sample_size(20);

    // Simulate the full frame processing pipeline:
    // AVCC data → Annex B conversion → write_sample
    group.bench_function("avcc_convert_and_sample_1080p", |b| {
        b.to_async(&rt).iter(|| async {
            let track = rtsp2webrtc::webrtc_peer::create_video_track();

            // Simulate 1080p IDR frame (~100KB AVCC)
            let sps_pps = vec![
                vec![0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x1f],
                vec![0x00, 0x00, 0x00, 0x01, 0x68, 0xeb, 0xe3, 0xcb],
            ];

            let frame_size = 100_000;
            let mut avcc_data = Vec::with_capacity(frame_size + 4);
            avcc_data.extend_from_slice(&(frame_size as u32).to_be_bytes());
            avcc_data.push(0x65); // IDR
            avcc_data.extend(std::iter::repeat(0xABu8).take(frame_size - 1));

            let annex_b = rtsp2webrtc::convert::avcc_to_annex_b(&avcc_data, &sps_pps, true);

            let sample = webrtc::media::Sample {
                data: bytes::Bytes::from(annex_b),
                duration: Duration::from_millis(33),
                ..Default::default()
            };

            // write_sample without peers is a no-op but tests the path
            let _ = track.write_sample(&sample).await;
        });
    });

    // Sustained throughput: 30fps of mixed IDR/P frames
    group.bench_function("30fps_mixed_frames", |b| {
        b.to_async(&rt).iter(|| async {
            let track = rtsp2webrtc::webrtc_peer::create_video_track();
            let sps_pps = vec![
                vec![0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x1f],
                vec![0x00, 0x00, 0x00, 0x01, 0x68, 0xeb, 0xe3, 0xcb],
            ];

            for i in 0..30 {
                let is_idr = i == 0;
                let frame_size = if is_idr { 100_000 } else { 15_000 };

                let mut avcc_data = Vec::with_capacity(frame_size + 4);
                avcc_data.extend_from_slice(&(frame_size as u32).to_be_bytes());
                avcc_data.push(if is_idr { 0x65 } else { 0x61 });
                avcc_data.extend(std::iter::repeat(0xABu8).take(frame_size - 1));

                let annex_b = rtsp2webrtc::convert::avcc_to_annex_b(&avcc_data, &sps_pps, is_idr);

                let sample = webrtc::media::Sample {
                    data: bytes::Bytes::from(annex_b),
                    duration: Duration::from_millis(33),
                    ..Default::default()
                };

                let _ = track.write_sample(&sample).await;
            }
        });
    });

    group.finish();
}

criterion_group!(benches, bench_peer_connection, bench_frame_throughput);
criterion_main!(benches);
