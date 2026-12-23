use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use crate::error::ClientError;
use crate::http::encode_segment;
use crate::markdown::{MdImage, image::attributes};
use crate::models::Blob;

/// Largest SVG source a client draws.
pub const MAX_IMAGE_BYTES: usize = 512 * 1024;
/// Longest side of a drawn image in logical pixels.
pub const MAX_IMAGE_SIDE: f32 = 760.0;

const DEFAULT_SIZE: (f32, f32) = (300.0, 150.0);
const CACHED_IMAGES: usize = 32;

/// SVG within the size limit and without outside references, to be drawn only as an image.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgImage {
    source: String,
    size: (f32, f32),
}

fn refuse(message: &str) -> ClientError {
    ClientError::InvalidInput {
        message: message.to_owned(),
    }
}

impl SvgImage {
    /// Checks `source` and blanks every link that leaves the document.
    pub fn parse(source: &str) -> Result<Self, ClientError> {
        if source.len() > MAX_IMAGE_BYTES {
            return Err(refuse("image is too large to draw"));
        }
        if source.contains("<!ENTITY") {
            return Err(refuse("image declares XML entities"));
        }
        let root = root_attributes(source).ok_or_else(|| refuse("image is not an SVG"))?;
        Ok(Self {
            source: without_outside_links(source),
            size: natural_size(&root),
        })
    }

    /// Cleaned SVG source for a renderer that treats it as an image.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// `data:` URL for an image element, where scripts and outside loads are disabled.
    #[must_use]
    pub fn data_url(&self) -> String {
        format!("data:image/svg+xml,{}", encode_segment(&self.source))
    }

    /// Width and height stated by the SVG itself.
    #[must_use]
    pub const fn natural_size(&self) -> (f32, f32) {
        self.size
    }

    /// Size to draw for the author's `width` and `height`, capped at [`MAX_IMAGE_SIDE`].
    #[must_use]
    pub fn drawn_size(&self, width: Option<u32>, height: Option<u32>) -> (f32, f32) {
        let (natural_w, natural_h) = self.size;
        let asked = |side: Option<u32>| side.and_then(|n| n.to_string().parse::<f32>().ok());
        let (w, h) = match (asked(width), asked(height)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * natural_h / natural_w),
            (None, Some(h)) => (h * natural_w / natural_h, h),
            (None, None) => self.size,
        };
        let scale = (MAX_IMAGE_SIDE / w).min(MAX_IMAGE_SIDE / h).min(1.0);
        ((w * scale).max(1.0), (h * scale).max(1.0))
    }
}

impl TryFrom<&Blob> for SvgImage {
    type Error = ClientError;

    fn try_from(blob: &Blob) -> Result<Self, ClientError> {
        match &blob.content {
            Some(text) if !blob.binary && !blob.too_large => Self::parse(text),
            _ => Err(refuse("image format is not supported")),
        }
    }
}

fn root_attributes(source: &str) -> Option<Vec<(&str, &str)>> {
    let mut from = 0;
    loop {
        let at = from + source.get(from..)?.find('<')?;
        let rest = source.get(at..)?;
        let close = if rest.starts_with("<!--") {
            "-->"
        } else if rest.starts_with("<?") {
            "?>"
        } else if rest.starts_with("<!") {
            ">"
        } else {
            let named = rest
                .strip_prefix("<svg")?
                .starts_with(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'));
            return named.then(|| attributes(source, at + 4))?.map(|(_, a)| a);
        };
        from = at + rest.find(close)? + close.len();
    }
}

fn natural_size(root: &[(&str, &str)]) -> (f32, f32) {
    let number = |text: &str| {
        text.parse::<f32>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.0)
    };
    let attr = |name: &str| root.iter().find(|(key, _)| *key == name).map(|(_, v)| *v);
    let side = |name: &str| {
        let value = attr(name)?.trim();
        number(value.strip_suffix("px").unwrap_or(value))
    };
    let view = attr("viewBox").and_then(|value| {
        let mut parts = value
            .split(|c: char| c == ',' || c.is_ascii_whitespace())
            .filter(|p| !p.is_empty())
            .skip(2);
        Some((number(parts.next()?)?, number(parts.next()?)?))
    });
    match (side("width"), side("height"), view) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some((vw, vh))) => (w, w * vh / vw),
        (None, Some(h), Some((vw, vh))) => (h * vw / vh, h),
        (None, None, Some(view)) => view,
        (w, h, None) => (w.unwrap_or(DEFAULT_SIZE.0), h.unwrap_or(DEFAULT_SIZE.1)),
    }
}

fn without_outside_links(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find("href") {
        let (head, tail) = rest.split_at(at + 4);
        out.push_str(head);
        rest = tail;
        let Some(value) = tail.trim_start().strip_prefix('=').map(str::trim_start) else {
            continue;
        };
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            continue;
        };
        let Some((link, after)) = value.get(1..).and_then(|v| v.split_once(quote)) else {
            continue;
        };
        let inside = link.starts_with("data:") || (link.starts_with('#') && !link.contains('/'));
        if !inside {
            out.push('=');
            out.push(quote);
            out.push(quote);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

type ImageKey = (String, String, String);
type ImageResult = Result<Arc<SvgImage>, ClientError>;

#[derive(Clone, Default)]
pub(crate) struct ImageCache(Arc<Mutex<VecDeque<(ImageKey, ImageResult)>>>);

impl ImageCache {
    pub(crate) fn get(&self, image: &MdImage) -> Option<ImageResult> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|((repo, git_ref, path), _)| {
                *path == image.path && *git_ref == image.git_ref && *repo == image.repo
            })
            .map(|(_, result)| result.clone())
    }

    pub(crate) fn put(&self, image: &MdImage, result: &ImageResult) {
        let settled = match result {
            Ok(_) | Err(ClientError::InvalidInput { .. }) => true,
            Err(err) => err.is_not_found(),
        };
        if !settled || !image.is_pinned() || self.get(image).is_some() {
            return;
        }
        let key = (
            image.repo.clone(),
            image.git_ref.clone(),
            image.path.clone(),
        );
        let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if slots.len() >= CACHED_IMAGES {
            slots.pop_front();
        }
        slots.push_back((key, result.clone()));
    }
}
