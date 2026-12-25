use std::sync::Arc;

use anvil_client::{MdImage, SvgImage};
use gpui::prelude::*;
use gpui::{Context, DevicePixels, Global, RenderImage, SvgRenderer, SvgSize, px, size};

use crate::model::backend::DesktopBackend;

use super::AnvilApp;

const RASTER_SCALE: f32 = 2.0;
const MAX_RASTER_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct Drawn {
    pub(super) raster: Arc<RenderImage>,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl Drawn {
    fn bytes(&self) -> usize {
        self.raster.as_bytes(0).map_or(0, <[u8]>::len)
    }
}

struct Slot {
    image: MdImage,
    loading: bool,
    stale: bool,
    drawn: Option<Drawn>,
}

pub(super) struct ImageSlots {
    backend: Arc<DesktopBackend>,
    slots: Vec<Slot>,
}

impl Global for ImageSlots {}

impl ImageSlots {
    pub(super) const fn new(backend: Arc<DesktopBackend>) -> Self {
        Self {
            backend,
            slots: Vec::new(),
        }
    }

    fn claim(&mut self, image: &MdImage) -> (Option<Drawn>, bool) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.image == *image) {
            let load = slot.stale && !slot.loading;
            slot.loading |= load;
            return (slot.drawn.clone(), load);
        }
        self.slots.push(Slot {
            image: image.clone(),
            loading: true,
            stale: false,
            drawn: None,
        });
        (None, true)
    }

    fn finish(&mut self, image: &MdImage, drawn: Option<Drawn>) -> Option<Drawn> {
        let used: usize = self
            .slots
            .iter()
            .filter(|s| s.image != *image)
            .filter_map(|s| s.drawn.as_ref())
            .map(Drawn::bytes)
            .sum();
        let slot = self.slots.iter_mut().find(|s| s.image == *image)?;
        slot.loading = false;
        slot.stale = false;
        std::mem::replace(
            &mut slot.drawn,
            drawn.filter(|d| used + d.bytes() <= MAX_RASTER_BYTES),
        )
    }

    pub(super) fn refresh(&mut self) {
        for slot in &mut self.slots {
            slot.stale = true;
        }
    }

    pub(super) fn take_all(&mut self) -> Vec<Drawn> {
        self.slots.drain(..).filter_map(|s| s.drawn).collect()
    }
}

fn rasterize(renderer: &SvgRenderer, svg: &SvgImage, image: &MdImage) -> Option<Drawn> {
    let (width, height) = svg.drawn_size(image.width, image.height);
    let (natural_w, natural_h) = svg.natural_size();
    let scale = (width / natural_w).min(height / natural_h) * RASTER_SCALE;
    let side = |n: f32| DevicePixels::from(px((n * scale).max(1.0)).scale(1.0));
    let parsed = renderer.parse_svg(svg.source().as_bytes()).ok()?;
    let raster = renderer
        .render_parsed(
            &parsed,
            SvgSize::ExactSize(size(side(natural_w), side(natural_h))),
        )
        .ok()?;
    Some(Drawn {
        raster,
        width,
        height,
    })
}

pub(super) fn drawn_image(image: &MdImage, cx: &mut Context<AnvilApp>) -> Option<Drawn> {
    if !cx.has_global::<ImageSlots>() {
        return None;
    }
    let slots = cx.global_mut::<ImageSlots>();
    let (drawn, load) = slots.claim(image);
    if load {
        let fetch = slots.backend.load_image(image.clone());
        let renderer = cx.svg_renderer();
        let image = image.clone();
        cx.spawn(async move |app, cx| {
            let next = match fetch.await {
                Ok(svg) => {
                    let asked = image.clone();
                    cx.background_spawn(async move { rasterize(&renderer, &svg, &asked) })
                        .await
                }
                Err(_) => None,
            };
            app.update(cx, |_, cx| {
                let old = cx.global_mut::<ImageSlots>().finish(&image, next);
                if let Some(old) = old {
                    cx.drop_image(old.raster, None);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;
    use anvil_client::ClientConfig;

    fn renderer() -> SvgRenderer {
        SvgRenderer::new(Arc::new(()))
    }

    fn image(path: &str, width: Option<u32>) -> MdImage {
        MdImage {
            repo: "anvil-ui".into(),
            git_ref: "staging".into(),
            path: path.into(),
            width,
            height: None,
        }
    }

    #[test]
    fn this_readme_logo_draws_at_the_size_the_title_asks_for() -> Result<(), String> {
        let svg = SvgImage::parse(include_str!("../../../../assets/logo/anvil-light.svg"))
            .map_err(|e| e.to_string())?;
        let drawn = rasterize(&renderer(), &svg, &image("a.svg", Some(48))).ok_or("not drawn")?;
        assert_eq!((drawn.width, drawn.height), (48.0, 48.0));
        assert_eq!(drawn.bytes(), 96 * 96 * 4);
        assert_eq!(drawn.raster.as_bytes(0).and_then(|b| b.get(3)), Some(&255));
        Ok(())
    }

    #[test]
    fn a_local_file_named_inside_an_svg_is_never_read() -> Result<(), String> {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/design/app-icon.png"
        );
        assert!(std::path::Path::new(file).is_file());
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:x="http://www.w3.org/1999/xlink" width="8" height="8"><script>alert(1)</script><image width="8" height="8" href="{file}"/><image width="8" height="8" x:href="{file}"/></svg>"#
        );
        let raw = renderer()
            .render_single_frame(source.as_bytes(), 1.0)
            .map_err(|e| e.to_string())?;
        assert!(raw.as_bytes(0).is_some_and(|b| b.iter().any(|&v| v != 0)));
        let svg = SvgImage::parse(&source).map_err(|e| e.to_string())?;
        let drawn = rasterize(&renderer(), &svg, &image("a.svg", None)).ok_or("not drawn")?;
        assert!(
            drawn
                .raster
                .as_bytes(0)
                .is_some_and(|b| b.iter().all(|&v| v == 0))
        );
        Ok(())
    }

    #[test]
    fn a_page_loads_each_image_once_and_again_only_after_a_refresh() -> Result<(), String> {
        let backend = DesktopBackend::connect(ClientConfig::new("http://127.0.0.1:1"), None)
            .map_err(|e| e.to_string())?;
        let mut slots = ImageSlots::new(Arc::new(backend));
        let logo = image("a.svg", None);
        assert!(slots.claim(&logo).1);
        assert!(!slots.claim(&logo).1);
        let svg =
            SvgImage::parse(r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#)
                .map_err(|e| e.to_string())?;
        assert!(
            slots
                .finish(&logo, rasterize(&renderer(), &svg, &logo))
                .is_none()
        );
        assert!(matches!(slots.claim(&logo), (Some(_), false)));
        slots.refresh();
        assert!(matches!(slots.claim(&logo), (Some(_), true)));
        assert!(slots.finish(&logo, None).is_some());
        assert!(matches!(slots.claim(&logo), (None, false)));
        assert!(slots.take_all().is_empty());
        assert!(slots.finish(&logo, None).is_none());
        Ok(())
    }
}
