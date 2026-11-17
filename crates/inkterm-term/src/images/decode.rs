//! Pixel decoding under limits (SEC-5): encoded formats through the `image` crate with limits
//! taken from the header before any pixel buffer is allocated, raw RGB/RGBA buffers, a
//! streaming base64 decoder and a two-thread decode pool with a 2 s timeout.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use image::{ImageDecoder, ImageFormat, ImageReader, Limits};

use super::limits::{ImageError, ImageLimits};

/// Decode timeout of the pool (SEC-5).
pub const DECODE_TIMEOUT: Duration = Duration::from_secs(2);

/// A decoded image: RGBA8, premultiplied alpha, row-major, `width * height * 4` bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Premultiplies straight RGBA in place.
pub fn premultiply(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a == 255 {
            continue;
        }
        for c in &mut px[..3] {
            // Rounded division by 255.
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
}

/// Formats accepted by [`decode_encoded`] (SPEC FR-IMG-4).
fn allowed(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Gif
            | ImageFormat::WebP
            | ImageFormat::Bmp
    )
}

fn reader(bytes: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>, ImageError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| ImageError::Invalid)?;
    match reader.format() {
        Some(f) if allowed(f) => Ok(reader),
        _ => Err(ImageError::Unsupported),
    }
}

/// Reads only the header of an encoded image and returns its pixel size.
pub fn encoded_dimensions(bytes: &[u8]) -> Result<(u32, u32), ImageError> {
    reader(bytes)?
        .into_dimensions()
        .map_err(|_| ImageError::Invalid)
}

/// Decodes PNG, JPEG, GIF (first frame), WebP or BMP. The header is inspected first and the
/// decoder gets strict width/height limits and an allocation budget, so an oversize image
/// is refused before its pixel buffer exists.
pub fn decode_encoded(bytes: &[u8], limits: &ImageLimits) -> Result<DecodedImage, ImageError> {
    let (w, h) = encoded_dimensions(bytes)?;
    limits.check_dims(w, h)?;
    let mut dec = reader(bytes)?
        .into_decoder()
        .map_err(|_| ImageError::Invalid)?;
    // Peak memory is the decoded buffer plus the RGBA copy made below: refuse formats whose
    // sum exceeds twice the RGBA limit (16-bit images above 2/3 of `max_pixels`).
    let px = u64::from(w) * u64::from(h);
    let decoded_bpp = u64::from(dec.color_type().bytes_per_pixel());
    if px.saturating_mul(decoded_bpp + 4) > limits.max_rgba_bytes().saturating_mul(2) {
        return Err(ImageError::TooLarge);
    }
    let mut dec_limits = Limits::default();
    dec_limits.max_image_width = Some(limits.max_dimension);
    dec_limits.max_image_height = Some(limits.max_dimension);
    dec_limits.max_alloc = Some(limits.max_rgba_bytes().saturating_mul(2));
    dec.set_limits(dec_limits).map_err(|e| match e {
        image::ImageError::Limits(_) => ImageError::TooLarge,
        _ => ImageError::Invalid,
    })?;
    let img = image::DynamicImage::from_decoder(dec).map_err(|e| match e {
        image::ImageError::Limits(_) => ImageError::TooLarge,
        _ => ImageError::Invalid,
    })?;
    let rgba8 = img.into_rgba8();
    let (width, height) = rgba8.dimensions();
    limits.check_dims(width, height)?;
    let mut rgba = rgba8.into_raw();
    premultiply(&mut rgba);
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

/// Converts a raw 24-bit RGB or 32-bit RGBA buffer (kitty `f=24` / `f=32`).
pub fn decode_raw(
    bytes: &[u8],
    width: u32,
    height: u32,
    has_alpha: bool,
    limits: &ImageLimits,
) -> Result<DecodedImage, ImageError> {
    limits.check_dims(width, height)?;
    let bpp: usize = if has_alpha { 4 } else { 3 };
    let pixels = width as usize * height as usize;
    if bytes.len() != pixels * bpp {
        return Err(ImageError::Invalid);
    }
    let mut rgba = Vec::with_capacity(pixels * 4);
    if has_alpha {
        rgba.extend_from_slice(bytes);
        premultiply(&mut rgba);
    } else {
        for px in bytes.as_chunks::<3>().0 {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
    }
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

/// Incremental base64 decoder (standard and URL-safe alphabets, whitespace skipped, padding
/// ends the data). Chunks may split quads anywhere.
#[derive(Debug, Default, Clone)]
pub struct Base64Stream {
    acc: u32,
    bits: u32,
    done: bool,
}

impl Base64Stream {
    /// Appends the decoded bytes of `input` to `out`, refusing to grow `out` beyond `cap`.
    pub fn push(&mut self, input: &[u8], out: &mut Vec<u8>, cap: usize) -> Result<(), ImageError> {
        for &b in input {
            if self.done && b != b'=' && !b.is_ascii_whitespace() {
                // Data after padding starts a new quad (padding at a chunk boundary does
                // not end the stream).
                *self = Self::default();
            }
            let v = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' | b'-' => 62,
                b'/' | b'_' => 63,
                b'=' => {
                    self.done = true;
                    continue;
                }
                b' ' | b'\t' | b'\r' | b'\n' => continue,
                _ => return Err(ImageError::Invalid),
            };
            self.acc = (self.acc << 6) | u32::from(v);
            self.bits += 6;
            if self.bits >= 8 {
                self.bits -= 8;
                if out.len() >= cap {
                    return Err(ImageError::TooLarge);
                }
                out.push((self.acc >> self.bits) as u8);
                self.acc &= (1 << self.bits) - 1;
            }
        }
        Ok(())
    }
}

/// Decodes a whole base64 string, capped at `cap` decoded bytes.
pub fn base64_decode(input: &[u8], cap: usize) -> Result<Vec<u8>, ImageError> {
    let mut out = Vec::with_capacity((input.len() / 4 * 3 + 3).min(cap.min(1 << 20)));
    Base64Stream::default().push(input, &mut out, cap)?;
    Ok(out)
}

/// Result of a pool job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeOutcome {
    Done(DecodedImage),
    Failed(ImageError),
}

/// The pool queue is full: the image is dropped (the sender gets an error reply).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Busy;

/// Jobs waiting for a worker; beyond this [`DecodePool::submit`] returns [`Busy`].
pub const QUEUE_DEPTH: usize = 16;

type Job = Box<dyn FnOnce() -> Result<DecodedImage, ImageError> + Send>;

enum Msg {
    Started(u64, Instant),
    Finished(u64, Result<DecodedImage, ImageError>),
}

/// Two worker threads decoding images off the main thread, behind a bounded queue.
///
/// The 2 s timeout runs from the moment a worker **starts** a job, so a slow job never times
/// out the jobs queued behind it. A job that exceeds it is reported as
/// [`ImageError::Timeout`] and its late result is dropped; a job cancelled while still queued
/// is skipped by the workers.
pub struct DecodePool {
    jobs: Option<SyncSender<(u64, Job)>>,
    results: Receiver<Msg>,
    /// Deadline per submitted job; `None` while it waits in the queue.
    pending: HashMap<u64, Option<Instant>>,
    /// Tokens cancelled before a worker picked them up.
    cancelled: Arc<Mutex<HashSet<u64>>>,
    timeout: Duration,
    workers: Vec<JoinHandle<()>>,
}

impl DecodePool {
    /// Pool with the SEC-5 timeout of 2 s.
    pub fn new() -> Self {
        Self::with_timeout(DECODE_TIMEOUT)
    }

    /// Pool with a custom timeout (tests).
    pub fn with_timeout(timeout: Duration) -> Self {
        let (job_tx, job_rx) = sync_channel::<(u64, Job)>(QUEUE_DEPTH);
        let (res_tx, res_rx) = channel();
        let job_rx = Arc::new(Mutex::new(job_rx));
        let cancelled: Arc<Mutex<HashSet<u64>>> = Arc::default();
        let workers = (0..2)
            .filter_map(|n| {
                let job_rx = Arc::clone(&job_rx);
                let res_tx = res_tx.clone();
                let cancelled = Arc::clone(&cancelled);
                std::thread::Builder::new()
                    .name(format!("inkterm-img-{n}"))
                    .spawn(move || {
                        loop {
                            let next = match job_rx.lock() {
                                Ok(rx) => rx.recv(),
                                Err(_) => break,
                            };
                            let Ok((token, job)) = next else { break };
                            let skip = cancelled.lock().is_ok_and(|mut c| c.remove(&token));
                            if skip {
                                continue;
                            }
                            if res_tx.send(Msg::Started(token, Instant::now())).is_err() {
                                break;
                            }
                            let result = catch_unwind(AssertUnwindSafe(job))
                                .unwrap_or(Err(ImageError::Invalid));
                            if res_tx.send(Msg::Finished(token, result)).is_err() {
                                break;
                            }
                        }
                    })
                    .ok()
            })
            .collect();
        Self {
            jobs: Some(job_tx),
            results: res_rx,
            pending: HashMap::new(),
            cancelled,
            timeout,
            workers,
        }
    }

    /// Queues the decode of an encoded image under `token`.
    pub fn submit_encoded(
        &mut self,
        token: u64,
        bytes: Vec<u8>,
        limits: ImageLimits,
    ) -> Result<(), Busy> {
        self.submit(token, Box::new(move || decode_encoded(&bytes, &limits)))
    }

    /// Queues a raw pixel conversion under `token`.
    pub fn submit_raw(
        &mut self,
        token: u64,
        bytes: Vec<u8>,
        width: u32,
        height: u32,
        has_alpha: bool,
        limits: ImageLimits,
    ) -> Result<(), Busy> {
        self.submit(
            token,
            Box::new(move || decode_raw(&bytes, width, height, has_alpha, &limits)),
        )
    }

    /// Queues any decoding job under `token`; [`Busy`] when the queue is full.
    pub fn submit(&mut self, token: u64, job: Job) -> Result<(), Busy> {
        let tx = self.jobs.as_ref().ok_or(Busy)?;
        tx.try_send((token, job)).map_err(|_| Busy)?;
        self.pending.insert(token, None);
        Ok(())
    }

    /// Forgets a job: no result is reported for it, and a worker skips it if it has not
    /// started yet.
    pub fn cancel(&mut self, token: u64) {
        if let Some(None) = self.pending.remove(&token)
            && let Ok(mut c) = self.cancelled.lock()
        {
            c.insert(token);
        }
    }

    /// Jobs submitted and not yet reported.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// Collects finished jobs and timeouts. Results arriving after a timeout was reported
    /// (or after `cancel`) are dropped.
    pub fn poll(&mut self) -> Vec<(u64, DecodeOutcome)> {
        let mut out = Vec::new();
        while let Ok(msg) = self.results.try_recv() {
            match msg {
                Msg::Started(token, at) => {
                    if let Some(slot) = self.pending.get_mut(&token) {
                        *slot = Some(at + self.timeout);
                    }
                }
                Msg::Finished(token, result) => {
                    // No pending entry: it timed out or was cancelled; drop the result.
                    if let Some(deadline) = self.pending.remove(&token) {
                        let late = deadline.is_some_and(|d| Instant::now() > d);
                        out.push((
                            token,
                            match result {
                                Ok(img) if !late => DecodeOutcome::Done(img),
                                Ok(_) => DecodeOutcome::Failed(ImageError::Timeout),
                                Err(e) => DecodeOutcome::Failed(e),
                            },
                        ));
                    }
                }
            }
        }
        let now = Instant::now();
        let expired: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, d)| d.is_some_and(|d| now > d))
            .map(|(t, _)| *t)
            .collect();
        for token in expired {
            self.pending.remove(&token);
            out.push((token, DecodeOutcome::Failed(ImageError::Timeout)));
        }
        out
    }
}

impl Default for DecodePool {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DecodePool {
    fn drop(&mut self) {
        // Closing the job channel ends idle workers; busy ones finish their job and exit.
        self.jobs = None;
        self.workers.clear();
    }
}
