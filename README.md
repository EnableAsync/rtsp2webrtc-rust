# rtsp2webrtc

RTSP to WebRTC bridge — stream IP camera feeds to browsers in real time.

[中文文档](README_CN.md)

## Architecture

```
IP Camera (RTSP/RTP)
  → retina (TCP interleaved)
  → AVCC → Annex B conversion (with SPS/PPS injection)
  → WebRTC TrackLocalStaticSample
  → Browser <video>
```

## Requirements

- Rust 1.70+
- [coturn](https://github.com/coturn/coturn) or other TURN server (required for NAT traversal)

## Configuration

Edit `config.toml`:

```toml
[server]
listen = "0.0.0.0:8080"

[[server.ice_servers]]
urls = ["stun:stun.l.google.com:19302"]

# TURN server for NAT traversal
[[server.ice_servers]]
urls = ["turn:YOUR_SERVER:3478?transport=udp"]
username = "user"
credential = "pass"

[[cameras]]
id = "cam1"
url = "rtsp://admin:password@192.168.1.100:554/stream1"
```

## Usage

```bash
cargo run --release
```

Open `http://localhost:8080`, select a camera, click Connect.

## coturn Reference

```
listening-port=3478
realm=rtsp2webrtc
user=myuser:mypassword
fingerprint
external-ip=PUBLIC_IP/PRIVATE_IP
```

**Do not** enable `no-auth` — the webrtc-rs TURN client requires challenge-based auth.

## API

| Method | Path | Description |
|--------|------|-------------|
| GET | `/` | Player page |
| GET | `/api/cameras` | Camera list + ICE config |
| POST | `/api/offer/{camera_id}` | SDP offer → answer |

## Benchmark

Run with `cargo bench`.

### AVCC → Annex B Conversion

| Frame Size | Time | Throughput |
|------------|------|------------|
| 1 KB | 41 ns | 22.7 GiB/s |
| 10 KB | 221 ns | 42.1 GiB/s |
| 100 KB (1080p) | 4.7 µs | 19.5 GiB/s |
| 500 KB (4K) | 35 µs | 13.2 GiB/s |

### Frame Pipeline

| Scenario | Time |
|----------|------|
| 1080p IDR frame (convert + write_sample) | 8.9 µs |
| 30fps mixed frames (1 IDR + 29 P) | 36.8 µs |
| PeerConnection creation (with ICE gathering) | ~3.2 s |

Conversion throughput far exceeds real-time requirements. The 30fps pipeline takes 36.8 µs total, well under the 33ms frame interval.

### Optimization Opportunities

| Direction | Effort | Impact |
|-----------|--------|--------|
| Trickle ICE | Medium | First-frame latency 3s → <100ms |
| Filter Docker bridge candidates | Low | ICE gathering time halved |
| Buffer pool reuse | Low | More stable P99 latency |
| Zero-copy Bytes chain | Medium | Skip memcpy for large frames |
| Lock-free ring buffer | High | Lower pipeline latency (already sufficient) |
