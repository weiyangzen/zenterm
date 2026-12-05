//! SVG rasterization that never touches the network or the filesystem.
//!
//! `usvg` itself has no network code; on top of that every `href` that is not
//! an embedded `data:` URI is refused (the default resolver would read local
//! files), embedded rasters are size- and pixel-capped, nested SVG images are
//! refused, and `<script>`/`<foreignObject>` are never executed (usvg ignores
//! them). Fonts come only from the local system font database.

use crate::raster::{PreviewError, RasterImage, check_dimensions};
use resvg::tiny_skia;
use resvg::usvg::{self, ImageHrefResolver, ImageKind, roxmltree};
use std::io::Read;
use std::sync::{Arc, OnceLock};

/// Largest SVG document accepted (after svgz decompression).
pub const MAX_SVG_BYTES: usize = 10 * 1024 * 1024;
/// Largest embedded (`data:`) raster accepted inside an SVG, encoded bytes.
pub const MAX_SVG_EMBEDDED_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Largest embedded raster accepted inside an SVG, decoded pixels.
pub const MAX_SVG_EMBEDDED_IMAGE_PIXELS: u64 = 16 * 1024 * 1024;
/// Most XML nodes accepted.
const MAX_SVG_NODES: u32 = 1_000_000;
/// Deepest element nesting accepted (usvg converts recursively).
const MAX_SVG_DEPTH: usize = 256;
/// Upper bound for `max_px`.
const MAX_SVG_OUTPUT_SIDE: u32 = 8192;

/// Process-wide local font database (system fonts, loaded once on first use).
fn fontdb() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

/// Resolver that only accepts small embedded PNG/JPEG/GIF/WebP data URIs.
fn offline_resolver() -> ImageHrefResolver<'static> {
    ImageHrefResolver {
        resolve_data: Box::new(|mime: &str, data: Arc<Vec<u8>>, _opts: &usvg::Options| {
            if !(mime.starts_with("image/") || mime == "text/plain") || mime.contains("svg") {
                return None;
            }
            if data.len() > MAX_SVG_EMBEDDED_IMAGE_BYTES {
                tracing::debug!(len = data.len(), "svg: embedded image too large");
                return None;
            }
            check_dimensions(&data, MAX_SVG_EMBEDDED_IMAGE_PIXELS).ok()?;
            match image::guess_format(&data).ok()? {
                image::ImageFormat::Png => Some(ImageKind::PNG(data)),
                image::ImageFormat::Jpeg => Some(ImageKind::JPEG(data)),
                image::ImageFormat::Gif => Some(ImageKind::GIF(data)),
                image::ImageFormat::WebP => Some(ImageKind::WEBP(data)),
                _ => None,
            }
        }),
        resolve_string: Box::new(|href: &str, _opts: &usvg::Options| {
            tracing::debug!(href_len = href.len(), "svg: external href refused");
            None
        }),
    }
}

fn decompress_svgz(bytes: &[u8]) -> Result<Vec<u8>, PreviewError> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(MAX_SVG_BYTES as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| PreviewError::Decode(e.to_string()))?;
    if out.len() > MAX_SVG_BYTES {
        return Err(PreviewError::TooLarge {
            size: out.len() as u64,
            limit: MAX_SVG_BYTES as u64,
        });
    }
    Ok(out)
}

/// Index just past the first `needle` at or after `from` (or the end).
fn skip_past(b: &[u8], from: usize, needle: &[u8]) -> usize {
    b.get(from..)
        .and_then(|rest| rest.windows(needle.len()).position(|w| w == needle))
        .map_or(b.len(), |p| from + p + needle.len())
}

/// Linear, non-recursive scan of the raw XML for its maximum element depth,
/// run *before* the (recursive) XML/SVG parsers so adversarial nesting cannot
/// overflow the stack. Also refuses DTD entity values containing markup,
/// since entity expansion could otherwise nest elements the scan cannot see.
fn prescan(text: &str) -> Result<usize, PreviewError> {
    let too_deep = || PreviewError::Decode("svg nesting too deep".into());
    let b = text.as_bytes();
    let (mut i, mut depth, mut max) = (0usize, 0usize, 0usize);
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &b[i..];
        if rest.starts_with(b"<!--") {
            i = skip_past(b, i + 4, b"-->");
        } else if rest.starts_with(b"<![CDATA[") {
            i = skip_past(b, i + 9, b"]]>");
        } else if rest.starts_with(b"<?") {
            i = skip_past(b, i + 2, b"?>");
        } else if rest.starts_with(b"<!") {
            // DOCTYPE (with optional internal subset) or a stray declaration.
            let (mut j, mut quote, mut bracket) = (i + 2, 0u8, 0usize);
            while j < b.len() {
                let c = b[j];
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    } else if c == b'<' {
                        return Err(PreviewError::Decode("svg DTD entity contains markup".into()));
                    }
                } else {
                    match c {
                        b'"' | b'\'' => quote = c,
                        b'[' => bracket += 1,
                        b']' => bracket = bracket.saturating_sub(1),
                        b'>' if bracket == 0 => break,
                        _ => {}
                    }
                }
                j += 1;
            }
            i = j + 1;
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            i = skip_past(b, i + 2, b">");
        } else {
            // Start tag: find its end outside quoted attribute values.
            let (mut j, mut quote) = (i + 1, 0u8);
            while j < b.len() {
                let c = b[j];
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'>' {
                    break;
                }
                j += 1;
            }
            if b.get(j.wrapping_sub(1)) != Some(&b'/') {
                depth += 1;
                max = max.max(depth);
                if depth > MAX_SVG_DEPTH {
                    return Err(too_deep());
                }
            }
            i = j + 1;
        }
    }
    Ok(max)
}

/// Rasterize an SVG (or gzip-compressed SVGZ) so that it fits a
/// `max_px` × `max_px` box (aspect ratio kept; the longer side becomes
/// `max_px`, clamped to 1..=8192). Output is straight RGBA.
pub fn render_svg(bytes: &[u8], max_px: u32) -> Result<RasterImage, PreviewError> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err(PreviewError::TooLarge {
            size: bytes.len() as u64,
            limit: MAX_SVG_BYTES as u64,
        });
    }
    let owned;
    let data = if bytes.starts_with(&[0x1f, 0x8b]) {
        owned = decompress_svgz(bytes)?;
        &owned[..]
    } else {
        bytes
    };
    let text = std::str::from_utf8(data).map_err(|_| PreviewError::Decode("svg is not UTF-8".into()))?;
    prescan(text)?;
    let xml_opts = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: MAX_SVG_NODES,
    };
    let doc = roxmltree::Document::parse_with_options(text, xml_opts)
        .map_err(|e| PreviewError::Decode(e.to_string()))?;

    let opts = usvg::Options {
        resources_dir: None,
        image_href_resolver: offline_resolver(),
        fontdb: fontdb(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_xmltree(&doc, &opts).map_err(|e| PreviewError::Decode(e.to_string()))?;

    let size = tree.size();
    let (w, h) = (size.width(), size.height());
    let side = max_px.clamp(1, MAX_SVG_OUTPUT_SIDE) as f32;
    let scale = side / w.max(h);
    let pw = ((w * scale).round() as u32).clamp(1, MAX_SVG_OUTPUT_SIDE);
    let ph = ((h * scale).round() as u32).clamp(1, MAX_SVG_OUTPUT_SIDE);
    let mut pixmap =
        tiny_skia::Pixmap::new(pw, ph).ok_or_else(|| PreviewError::Decode("invalid raster size".into()))?;
    let transform = tiny_skia::Transform::from_scale(pw as f32 / w, ph as f32 / h);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut rgba = Vec::with_capacity(pw as usize * ph as usize * 4);
    for p in pixmap.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok(RasterImage {
        width: pw,
        height: ph,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Duration;

    fn pixel(img: &RasterImage, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * img.width + x) * 4) as usize;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]]
    }

    #[test]
    fn renders_and_scales() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#ff0000"/></svg>"##;
        let img = render_svg(svg, 64).unwrap();
        assert_eq!((img.width, img.height), (64, 32));
        assert_eq!(img.rgba.len(), 64 * 32 * 4);
        assert_eq!(pixel(&img, 10, 10), [255, 0, 0, 255]);
    }

    #[test]
    fn script_and_foreign_object_are_inert() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4" onload="alert(1)"><script>alert(1)</script><foreignObject width="4" height="4"><div xmlns="http://www.w3.org/1999/xhtml">x</div></foreignObject></svg>"#;
        let img = render_svg(svg, 4).unwrap();
        assert!(img.rgba.chunks(4).all(|p| p[3] == 0));
    }

    #[test]
    fn never_connects_or_reads_files() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let port = l.local_addr().unwrap().port();
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("a.png");
        std::fs::write(&local, crate::raster::tests::png(4, 4)).unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="4" height="4">
            <style>@import url(http://127.0.0.1:{port}/a.css); @font-face {{ font-family: x; src: url(http://127.0.0.1:{port}/f.woff); }}</style>
            <image xlink:href="http://127.0.0.1:{port}/i.png" width="4" height="4"/>
            <image href="{}" width="4" height="4"/>
            <use href="http://127.0.0.1:{port}/s.svg#x"/>
            <text font-family="x" y="3">hi</text></svg>"#,
            local.display()
        );
        let img = render_svg(svg.as_bytes(), 4).unwrap();
        // The local PNG must not have been drawn (it is opaque).
        assert!(img.rgba.chunks(4).all(|p| p != [10, 20, 30, 255]));
        std::thread::sleep(Duration::from_millis(100));
        assert!(l.accept().is_err(), "renderer connected to the listener");
    }

    #[test]
    fn small_embedded_png_allowed() {
        let png = crate::raster::tests::png(2, 2);
        let b64 = base64_encode(&png);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><image href="data:image/png;base64,{b64}" width="2" height="2"/></svg>"#
        );
        let img = render_svg(svg.as_bytes(), 2).unwrap();
        assert_eq!(pixel(&img, 0, 0)[3], 255);
    }

    #[test]
    fn hostile_documents_fail_cleanly() {
        let laughs = r#"<?xml version="1.0"?><!DOCTYPE l [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;"><!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;"><!ENTITY e "&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;"><!ENTITY f "&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;">]><svg xmlns="http://www.w3.org/2000/svg"><text>&f;&f;&f;&f;&f;&f;&f;&f;</text></svg>"#;
        let _ = render_svg(laughs.as_bytes(), 16);
    }

    #[test]
    fn max_depth_is_accepted() {
        let ok = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">{}<rect width="2" height="2"/>{}</svg>"#,
            "<g>".repeat(MAX_SVG_DEPTH - 2),
            "</g>".repeat(MAX_SVG_DEPTH - 2)
        );
        assert!(render_svg(ok.as_bytes(), 2).is_ok());
    }

    #[test]
    fn prescan_depth() {
        assert_eq!(
            prescan("<a><b/><c x='>' y=\"/>\"><!-- <d> --><![CDATA[<e>]]></c></a>"),
            Ok(2)
        );
        assert_eq!(
            prescan("<?xml version='1.0'?><!DOCTYPE s [<!ENTITY e 'x'>]><s/>"),
            Ok(0)
        );
        assert!(prescan("<!DOCTYPE s [<!ENTITY e '<g><g>'>]><s>&e;</s>").is_err());
        assert!(prescan(&"<g>".repeat(MAX_SVG_DEPTH + 1)).is_err());
    }

    #[test]
    fn deep_nesting_refused() {
        let deep = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg">{}{}</svg>"#,
            "<g>".repeat(5000),
            "</g>".repeat(5000)
        );
        assert!(render_svg(deep.as_bytes(), 16).is_err());
        assert!(render_svg(b"\xff\xfe", 16).is_err());
        assert!(render_svg(b"<html/>", 16).is_err());
        assert!(matches!(
            render_svg(&vec![b' '; MAX_SVG_BYTES + 1], 16),
            Err(PreviewError::TooLarge { .. })
        ));
    }

    #[test]
    fn svgz_is_decompressed_with_cap() {
        use flate2::{Compression, write::GzEncoder};
        use std::io::Write;
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"/>"#;
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(svg).unwrap();
        assert_eq!(render_svg(&enc.finish().unwrap(), 8).unwrap().width, 8);
        let mut bomb = GzEncoder::new(Vec::new(), Compression::best());
        bomb.write_all(&vec![b' '; MAX_SVG_BYTES + 10]).unwrap();
        assert!(matches!(
            render_svg(&bomb.finish().unwrap(), 8),
            Err(PreviewError::TooLarge { .. })
        ));
    }

    fn base64_encode(data: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in data.chunks(3) {
            let n = (u32::from(c[0]) << 16)
                | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
                | u32::from(*c.get(2).unwrap_or(&0));
            for i in 0..4 {
                if i <= c.len() {
                    out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }
}
