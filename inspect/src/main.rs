//! Inspect MPIC headers and chunk layout without decoding pixels.
//! Run with `cargo run -p inspect -- image.mpic`.

use mpic::{FileHeader, Version};
use std::{
    env, fs,
    io::{self, Write},
    process::ExitCode,
};

const RAW_BYTES: u8 = 96;

fn inspect(data: &[u8], mut out: impl Write) -> io::Result<()> {
    let header = FileHeader::from_bytes(data).ok_or_else(|| {
        io::Error::other(if !cfg!(feature = "v2") && data.get(8) == Some(&2) {
            "V2 input requires --features v2"
        } else {
            "invalid or unsupported MPIC header"
        })
    })?;
    let version = header.version();
    let info = header.info();
    let (width, height) = (info.width(), info.height());
    if version == Version::V0 && (width % 8 != 0 || height % 8 != 0) {
        return Err(io::Error::other("V0 dimensions must be multiples of 8"));
    }
    let (cols, rows) = (width.div_ceil(8), height.div_ceil(8));
    let count = cols * rows;
    writeln!(
        out,
        "Magic: {:02X?}   Version: V{}",
        FileHeader::MAGIC,
        version.0
    )?;
    writeln!(
        out,
        "Width: {width} px   Height: {height} px   File: {} B",
        data.len()
    )?;
    writeln!(out, "Chunks: {count} ({cols} x {rows}, 8 x 8 px each)")?;
    writeln!(
        out,
        "Ratio = payload / {RAW_BYTES} B (excludes the 1-byte tag)"
    )?;
    writeln!(
        out,
        "\n   Chunk  Pixel X      Y      Offset   Tag  Format       Payload    Ratio"
    )?;

    let mut offset = FileHeader::MINIMAL_SIZE;
    for index in 0..count {
        let error =
            |reason: &str| io::Error::other(format!("chunk {index} at byte {offset}: {reason}"));
        let tag = *data.get(offset).ok_or_else(|| error("missing tag"))?;
        let (format, len) = match tag {
            0x05..=0x47 => ("LZ", tag),
            0x48 => ("6-bit packed", tag),
            RAW_BYTES => ("Uncompressed", tag),
            #[cfg(feature = "v2")]
            0x85..=0xc7 if version == Version::V2 => ("Delta packed", tag & 0x7f),
            _ => return Err(error(&format!("invalid tag 0x{tag:02X}"))),
        };
        if data.len() - offset - 1 < usize::from(len) {
            return Err(error("truncated payload"));
        }
        let x = index % cols * 8;
        let y = index / cols * 8;
        let ratio = f64::from(len) * 100.0 / f64::from(RAW_BYTES);
        writeln!(
            out,
            "{index:8}  {x:7}  {y:5}  {offset:10}  0x{tag:02X}  {format:12}  {len:4} B  {ratio:6.2}%"
        )?;
        offset += 1 + usize::from(len);
    }
    if offset < data.len() {
        writeln!(out, "Trailing bytes: {}", data.len() - offset)?;
    }
    out.flush()
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        eprintln!("Usage: inspect <file.mpic>");
        return ExitCode::FAILURE;
    };
    match fs::read(&path).and_then(|data| inspect(&data, io::BufWriter::new(io::stdout().lock()))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_blocks_and_payload_ratios() {
        let mut data = FileHeader::new(9, 9).unwrap().bytes().to_vec();
        data.extend([5, 0, 127, 0, 90, 0]);
        data.extend([72]);
        data.extend([0; 72]);
        data.extend([96]);
        data.extend([0; 96]);
        data.extend([5, 0, 127, 0, 90, 0]);
        let mut output = Vec::new();
        inspect(&data, &mut output).unwrap();
        let report = String::from_utf8(output).unwrap();
        let fields = report.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(fields.contains("Version: V1 Width: 9 px Height: 9 px"));
        assert!(fields.contains("0 0 0 9 0x05 LZ 5 B 5.21%"));
        assert!(fields.contains("1 8 0 15 0x48 6-bit packed 72 B 75.00%"));
        assert!(fields.contains("2 0 8 88 0x60 Uncompressed 96 B 100.00%"));
        assert!(fields.contains("3 8 8 185 0x05 LZ"));
    }

    #[test]
    fn rejects_invalid_layouts() {
        let mut data = FileHeader::new(8, 8).unwrap().bytes().to_vec();
        assert!(inspect(&data[..8], io::sink()).is_err());
        assert!(inspect(&data, io::sink()).is_err());
        data.extend([0x85, 0, 0, 0, 0, 0]);
        assert!(inspect(&data, io::sink()).is_err());
        data[9] = 0x48;
        assert!(inspect(&data, io::sink()).is_err());
    }

    #[cfg(feature = "v2")]
    #[test]
    fn delta_length_excludes_flag() {
        let data = [0, 109, 112, 105, 8, 0, 8, 0, 2, 0x85, 0, 0, 0, 0, 0];
        let mut output = Vec::new();
        inspect(&data, &mut output).unwrap();
        let report = String::from_utf8(output).unwrap();
        assert!(report.contains("0x85  Delta packed"));
        assert!(report.ends_with("5.21%\n"));
    }
}
