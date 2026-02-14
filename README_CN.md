# rtsp2webrtc

RTSP to WebRTC bridge — 将 IP 摄像头 RTSP 流转为 WebRTC，在浏览器中实时播放。

[English](README.md)

## 架构

```
IP Camera (RTSP/RTP)
  → retina (TCP interleaved)
  → AVCC → Annex B 转换 (含 SPS/PPS 注入)
  → WebRTC TrackLocalStaticSample
  → Browser <video>
```

## 依赖

- Rust 1.70+
- [coturn](https://github.com/coturn/coturn) 或其他 TURN server（NAT 穿透场景需要）

## 配置

编辑 `config.toml`：

```toml
[server]
listen = "0.0.0.0:8080"

[[server.ice_servers]]
urls = ["stun:stun.l.google.com:19302"]

# NAT 穿透需要 TURN
[[server.ice_servers]]
urls = ["turn:YOUR_SERVER:3478?transport=udp"]
username = "user"
credential = "pass"

[[cameras]]
id = "cam1"
url = "rtsp://admin:password@192.168.1.100:554/stream1"
```

## 运行

```bash
cargo run --release
```

浏览器访问 `http://localhost:8080`，选择摄像头，点击 Connect。

## coturn 配置参考

```
listening-port=3478
realm=rtsp2webrtc
user=myuser:mypassword
fingerprint
external-ip=PUBLIC_IP/PRIVATE_IP
```

**不要**同时开启 `no-auth`，否则 webrtc-rs TURN 客户端无法正常工作。

## API

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/` | 播放页面 |
| GET | `/api/cameras` | 摄像头列表 + ICE 配置 |
| POST | `/api/offer/{camera_id}` | SDP offer → answer |

## 性能

`cargo bench` 运行结果：

### AVCC → Annex B 转换

| 帧大小 | 耗时 | 吞吐 |
|--------|------|------|
| 1 KB | 41 ns | 22.7 GiB/s |
| 10 KB | 221 ns | 42.1 GiB/s |
| 100 KB (1080p) | 4.7 µs | 19.5 GiB/s |
| 500 KB (4K) | 35 µs | 13.2 GiB/s |

### 帧处理管道

| 场景 | 耗时 |
|------|------|
| 1080p IDR 帧 (convert + write_sample) | 8.9 µs |
| 30fps 混合帧 (1 IDR + 29 P) | 36.8 µs |
| PeerConnection 创建 (含 ICE gathering) | ~3.2 s |

转换层吞吐远超实时需求，30fps 管道总耗时 36.8 µs，远低于 33ms 帧间隔。

### 优化方向

| 方向 | 难度 | 收益 |
|------|------|------|
| Trickle ICE | 中 | 首帧延迟 3s → <100ms |
| 过滤 Docker 网桥等无用 candidate | 低 | ICE gathering 时间减半 |
| Buffer pool 复用，避免每帧堆分配 | 低 | P99 延迟更稳定 |
| 零拷贝 Bytes chain，省掉 SPS/PPS 合并拷贝 | 中 | 大帧少一次 memcpy |
| 无锁 ring buffer 替换 mpsc channel | 高 | 帧管道延迟降低（当前已足够快） |
