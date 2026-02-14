/// Parse AVCDecoderConfigurationRecord → Vec of SPS/PPS NALUs (Annex B).
#[allow(dead_code)]
pub fn parse_avc_decoder_config(extra: &[u8]) -> Vec<Vec<u8>> {
    let mut nalus = Vec::new();
    if extra.len() < 7 {
        return nalus;
    }
    let num_sps = (extra[5] & 0x1F) as usize;
    let mut offset = 6;

    // Parse SPS
    for _ in 0..num_sps {
        if offset + 2 > extra.len() {
            return nalus;
        }
        let len = u16::from_be_bytes([extra[offset], extra[offset + 1]]) as usize;
        offset += 2;
        if offset + len > extra.len() {
            return nalus;
        }
        let mut nalu = vec![0x00, 0x00, 0x00, 0x01];
        nalu.extend_from_slice(&extra[offset..offset + len]);
        nalus.push(nalu);
        offset += len;
    }

    // Parse PPS
    if offset >= extra.len() {
        return nalus;
    }
    let num_pps = extra[offset] as usize;
    offset += 1;
    for _ in 0..num_pps {
        if offset + 2 > extra.len() {
            return nalus;
        }
        let len = u16::from_be_bytes([extra[offset], extra[offset + 1]]) as usize;
        offset += 2;
        if offset + len > extra.len() {
            return nalus;
        }
        let mut nalu = vec![0x00, 0x00, 0x00, 0x01];
        nalu.extend_from_slice(&extra[offset..offset + len]);
        nalus.push(nalu);
        offset += len;
    }

    nalus
}

/// Convert AVCC frame data to Annex B.
/// If `is_idr`, prepend SPS/PPS NALUs.
pub fn avcc_to_annex_b(data: &[u8], sps_pps: &[Vec<u8>], is_idr: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + if is_idr { 256 } else { 0 });

    // Prepend SPS/PPS before IDR
    if is_idr {
        for nalu in sps_pps {
            out.extend_from_slice(nalu);
        }
    }

    // Convert 4-byte length prefix → start code
    let mut offset = 0;
    while offset + 4 <= data.len() {
        let len = u32::from_be_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]) as usize;
        offset += 4;
        if offset + len > data.len() {
            break;
        }
        out.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]);
        out.extend_from_slice(&data[offset..offset + len]);
        offset += len;
    }

    out
}
