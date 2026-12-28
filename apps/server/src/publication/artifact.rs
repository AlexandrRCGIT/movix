//! Bounded JSON Lines encoding. Title bodies are already canonical JSON from the collector.
use anyhow::{ensure, Result};
use movex_shared::catalog::Header;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Seek, Write},
};

const MAX_COMPRESSED: u64 = 512 << 20;
pub(super) const MAX_PLAIN: u64 = 3 << 30;
pub(super) const MAX_LINE: usize = 64 << 20;

struct Limited<W> {
    inner: W,
    remaining: u64,
}

impl<W: Write> Write for Limited<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() as u64 > self.remaining {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "catalog artifact exceeds size limit",
            ));
        }
        let n = self.inner.write(data)?;
        self.remaining -= n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(super) struct Lines<'a> {
    encoder: zstd::Encoder<'static, Limited<BufWriter<&'a mut File>>>,
    remaining: u64,
    count: u64,
}

impl<'a> Lines<'a> {
    pub fn new(file: &'a mut File, header: &Header) -> Result<Self> {
        let mut encoder = zstd::Encoder::new(
            Limited {
                inner: BufWriter::new(file),
                remaining: MAX_COMPRESSED,
            },
            3,
        )?;
        let header_line = serde_json::to_string(header)?;
        writeln!(encoder, "{header_line}")?;
        Ok(Self {
            encoder,
            remaining: MAX_PLAIN - header_line.len() as u64 - 1,
            count: header.count,
        })
    }

    pub fn write(&mut self, id: &str, body: Option<&str>) -> Result<()> {
        let id = serde_json::to_string(id)?;
        let prefix = match body {
            Some(_) => format!(r#"{{"op":"upsert","title_id":{id},"title":"#),
            None => format!(r#"{{"op":"delete","title_id":{id}"#),
        };
        let body = body.unwrap_or_default().as_bytes();
        let bytes = prefix.len() + body.len() + 2;
        if bytes > MAX_LINE || bytes as u64 > self.remaining {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "catalog JSON Lines exceed size limit",
            )
            .into());
        }
        ensure!(
            self.count > 0,
            "catalog contains more operations than declared"
        );
        self.encoder.write_all(prefix.as_bytes())?;
        self.encoder.write_all(body)?;
        self.encoder.write_all(b"}\n")?;
        self.remaining -= bytes as u64;
        self.count -= 1;
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        ensure!(self.count == 0, "incomplete catalog stream");
        self.encoder.finish()?.flush()?;
        Ok(())
    }
}

/// Read the finished compressed artifact, then reset it for streaming.
pub(super) fn fingerprint(file: &mut File) -> Result<(u64, String)> {
    let len = file.metadata()?.len();
    ensure!(
        (1..=MAX_COMPRESSED).contains(&len),
        "invalid compressed catalog size"
    );
    file.rewind()?;
    let mut sha = Sha256::new();
    let bytes = io::copy(&mut BufReader::new(&mut *file), &mut sha)?;
    ensure!(len == bytes, "catalog file length changed");
    file.rewind()?;
    Ok((len, format!("{:x}", sha.finalize())))
}
