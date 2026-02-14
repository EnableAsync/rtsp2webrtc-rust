use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use rtsp2webrtc::convert;

/// Realistic AVCDecoderConfigurationRecord (SPS + PPS)
fn sample_avc_config() -> Vec<u8> {
    let sps = vec![0x67, 0x64, 0x00, 0x1f, 0xac, 0xd9, 0x40, 0x50,
                   0x05, 0xbb, 0x01, 0x10, 0x00, 0x00, 0x03, 0x00,
                   0x10, 0x00, 0x00, 0x03, 0x03, 0xc0, 0xf1, 0x62,
                   0xe4, 0x80];
    let pps = vec![0x68, 0xeb, 0xe3, 0xcb, 0x22, 0xc0];

    let mut config = vec![
        0x01,       // version
        0x64,       // profile
        0x00,       // compat
        0x1f,       // level
        0xFF,       // length_size_minus_one = 3 (4 bytes)
        0xE1,       // num_sps = 1
    ];
    config.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    config.extend_from_slice(&sps);
    config.push(0x01); // num_pps = 1
    config.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    config.extend_from_slice(&pps);
    config
}

/// Generate fake AVCC frame with N NALUs
fn sample_avcc_frame(nalu_size: usize, nalu_count: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity((4 + nalu_size) * nalu_count);
    for i in 0..nalu_count {
        data.extend_from_slice(&(nalu_size as u32).to_be_bytes());
        // IDR NALU type for first, non-IDR for rest
        let nalu_type = if i == 0 { 0x65 } else { 0x61 };
        data.push(nalu_type);
        data.extend(std::iter::repeat(0xABu8).take(nalu_size - 1));
    }
    data
}

fn bench_parse_avc_config(c: &mut Criterion) {
    let config = sample_avc_config();
    c.bench_function("parse_avc_decoder_config", |b| {
        b.iter(|| convert::parse_avc_decoder_config(black_box(&config)))
    });
}

fn bench_avcc_to_annex_b(c: &mut Criterion) {
    let config = sample_avc_config();
    let sps_pps = convert::parse_avc_decoder_config(&config);

    let mut group = c.benchmark_group("avcc_to_annex_b");

    // Different frame sizes: 1KB, 10KB, 100KB, 500KB
    for &size in &[1_000, 10_000, 100_000, 500_000] {
        let frame = sample_avcc_frame(size, 1);
        group.throughput(Throughput::Bytes(frame.len() as u64));

        group.bench_with_input(
            BenchmarkId::new("non_idr", size),
            &frame,
            |b, frame| {
                b.iter(|| convert::avcc_to_annex_b(black_box(frame), black_box(&sps_pps), false))
            },
        );

        group.bench_with_input(
            BenchmarkId::new("idr", size),
            &frame,
            |b, frame| {
                b.iter(|| convert::avcc_to_annex_b(black_box(frame), black_box(&sps_pps), true))
            },
        );
    }

    group.finish();
}

fn bench_avcc_multi_nalu(c: &mut Criterion) {
    let config = sample_avc_config();
    let sps_pps = convert::parse_avc_decoder_config(&config);

    let mut group = c.benchmark_group("avcc_multi_nalu");

    // Multiple small NALUs (slice encoding)
    for &count in &[1, 4, 8, 16] {
        let frame = sample_avcc_frame(2000, count);
        group.throughput(Throughput::Bytes(frame.len() as u64));

        group.bench_with_input(
            BenchmarkId::new("nalus", count),
            &frame,
            |b, frame| {
                b.iter(|| convert::avcc_to_annex_b(black_box(frame), black_box(&sps_pps), false))
            },
        );
    }

    group.finish();
}

criterion_group!(
    benches,
    bench_parse_avc_config,
    bench_avcc_to_annex_b,
    bench_avcc_multi_nalu,
);
criterion_main!(benches);
