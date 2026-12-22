//! Anchored DrawingML pictures with an SVG extension on the PNG blip.
use super::{Package, REL};
use anyhow::Result;
use std::collections::BTreeSet;
use typst::layout::{FrameItem, Point};
use typst::visualize::ImageKind;
use typst_layout::Page;

impl Package {
    pub(super) fn media(&mut self, ext: &str, data: Vec<u8>) -> usize {
        let id = self.images.len() + 1;
        let name = format!("image{id}.{ext}");
        if let Some(objects) = self.native.objects() {
            objects.images.push_str(&format!(
                r#"<Relationship Id="rId{id}" Type="{REL}/image" Target="media/{name}"/>"#
            ));
        }
        self.images.push((name, data));
        id
    }

    pub(super) fn vector_picture(
        &mut self,
        pos: Point,
        page: Page,
        art: &mut String,
    ) -> Result<()> {
        let size = page.frame.size();
        let (width, height) = (size.x.to_pt(), size.y.to_pt());
        // Bound the raster allocation even when a drawing overflows its page.
        let scale = 2_f64.min(4096. / width.max(height));
        let options = typst_render::RenderOptions {
            pixel_per_pt: typst::utils::Scalar::new(scale),
            ..Default::default()
        };
        let png = typst_render::render(&page, &options).encode_png()?;
        let svg = if let Some((_, FrameItem::Image(image, ..))) = page.frame.items().next()
            && let ImageKind::Svg(svg) = image.kind()
            && !svg.data().starts_with(&[0x1f, 0x8b])
        {
            svg.data().to_vec()
        } else {
            typst_svg::svg(&page, &Default::default()).into_bytes()
        };
        let bitmap = self.media("png", png);
        let vector = self.media("svg", office_svg(svg));
        self.shape_id += 1;
        let id = self.shape_id;
        let emu = |n: f64| (n * 12700.).round() as i64;
        let (x, y) = (emu(pos.x.to_pt()), emu(pos.y.to_pt()));
        let (cx, cy) = (emu(width).max(1), emu(height).max(1));
        let drawing = self
            .native
            .objects()
            .map_or(art, |objects| &mut objects.drawing);
        drawing.push_str(&format!(r#"<w:r><w:drawing xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">
<wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="{id}" behindDoc="1" locked="0" layoutInCell="0" allowOverlap="1">
<wp:simplePos x="0" y="0"/>
<wp:positionH relativeFrom="page"><wp:posOffset>{x}</wp:posOffset></wp:positionH>
<wp:positionV relativeFrom="page"><wp:posOffset>{y}</wp:posOffset></wp:positionV>
<wp:extent cx="{cx}" cy="{cy}"/><wp:wrapNone/><wp:docPr id="{id}" name="Drawing {id}"/>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">
<pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="image{vector}.svg"/><pic:cNvPicPr/></pic:nvPicPr>
<pic:blipFill><a:blip r:embed="rId{bitmap}"><a:extLst>
<a:ext uri="{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}"><asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed="rId{vector}"/></a:ext>
</a:extLst></a:blip><a:stretch><a:fillRect/></a:stretch></pic:blipFill>
<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>
</pic:pic></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#));
        Ok(())
    }
}

fn is_gradient(node: roxmltree::Node<'_, '_>) -> bool {
    matches!(node.tag_name().name(), "linearGradient" | "radialGradient")
        && matches!(
            node.tag_name().namespace(),
            None | Some("http://www.w3.org/2000/svg")
        )
}

// Patch only the affected SVG attributes. Keep paths, transforms, stops and
// embedded images intact, including the IDs that Typst shares across shapes.
fn office_svg(data: Vec<u8>) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(&data) else {
        return data;
    };
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return data;
    };
    // LibreOffice 24.2 resolves the referenced stops and coordinates but
    // defaults to objectBoundingBox when the derived gradient omits its units.
    // Index explicit user-space definitions first so forward references work.
    let user_space: BTreeSet<_> = doc
        .descendants()
        .filter(|n| is_gradient(*n) && n.attribute("gradientUnits") == Some("userSpaceOnUse"))
        .filter_map(|n| n.attribute("id"))
        .collect();
    let mut result = String::new();
    let mut cursor = 0;
    for node in doc.descendants().filter(|n| n.is_element()) {
        if is_gradient(node)
            && !node.has_attribute("gradientUnits")
            && let Some(id) = node
                .attribute("href")
                .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
                .and_then(|href| href.strip_prefix('#'))
            && user_space.contains(id)
            && let Some(first) = node.attributes().next()
        {
            let start = first.range().start;
            result.push_str(&text[cursor..start]);
            result.push_str(r#"gradientUnits="userSpaceOnUse" "#);
            cursor = start;
        }
        // Word renders CSS 8-digit hex colors as black. Use SVG 1.1 opacity.
        for attr in node.attributes() {
            let opacity = match attr.name() {
                "fill" => "fill-opacity",
                "stroke" => "stroke-opacity",
                "stop-color" => "stop-opacity",
                _ => continue,
            };
            let value = attr.value();
            if attr.namespace().is_some()
                || node.has_attribute(opacity)
                || value.len() != 9
                || !value.starts_with('#')
                || !value[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                continue;
            }
            let Ok(alpha) = u8::from_str_radix(&value[7..], 16) else {
                continue;
            };
            let range = attr.range();
            result.push_str(&text[cursor..range.start]);
            result.push_str(&format!(
                r#"{}="{}" {opacity}="{:.6}""#,
                attr.name(),
                &value[..7],
                f64::from(alpha) / 255.
            ));
            cursor = range.end;
        }
    }
    if cursor == 0 {
        return data;
    }
    result.push_str(&text[cursor..]);
    result.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gradient_references_declare_user_space_without_changing_transforms_or_stops() {
        let input = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
            <linearGradient id="scaled" gradientTransform="scale(280 76)" href="#linear" xlink:href="#linear"/>
            <linearGradient id="linear" gradientUnits="userSpaceOnUse" x2="1">
                <stop offset="0" stop-color="#12265a"/><stop offset="1" stop-color="#16b6a3"/>
            </linearGradient>
            <radialGradient id="radial" gradientUnits="userSpaceOnUse"/>
            <radialGradient xlink:href="#radial" id="translated" gradientTransform="translate(3 4)"/>
        </svg>"##;
        let result = office_svg(input.to_vec());
        let doc = roxmltree::Document::parse(std::str::from_utf8(&result).unwrap()).unwrap();
        for (id, transform) in [
            ("scaled", "scale(280 76)"),
            ("translated", "translate(3 4)"),
        ] {
            let gradient = doc
                .descendants()
                .find(|n| n.attribute("id") == Some(id))
                .unwrap();
            assert_eq!(gradient.attribute("gradientUnits"), Some("userSpaceOnUse"));
            assert_eq!(gradient.attribute("gradientTransform"), Some(transform));
        }
        assert_eq!(
            doc.descendants()
                .filter(|n| n.tag_name().name() == "stop")
                .count(),
            2
        );
        assert_eq!(office_svg(result.clone()), result);
    }

    #[test]
    fn gradient_defaults_overrides_and_unrelated_links_are_untouched() {
        let input = br##"<svg xmlns="http://www.w3.org/2000/svg">
            <linearGradient id="base" gradientUnits="userSpaceOnUse"/>
            <linearGradient id="default"/>
            <linearGradient href="#base" gradientUnits="objectBoundingBox"/>
            <linearGradient href="#default"/>
            <linearGradient href="#missing"/>
            <linearGradient href="other.svg#base"/>
            <use href="#base"/>
        </svg>"##;
        assert_eq!(office_svg(input.to_vec()), input);
    }

    #[test]
    fn word_uses_svg11_opacity_for_translucent_colors() {
        let input = br##"<svg><path fill="#00880088" stroke="#ffffff80"/><stop stop-color="#00000000"/><path fill="#ff0000"/></svg>"##;
        let xml = office_svg(input.to_vec());
        let text = std::str::from_utf8(&xml).unwrap();
        let doc = roxmltree::Document::parse(text).unwrap();
        let path = doc.root_element().first_element_child().unwrap();
        assert_eq!(path.attribute("fill"), Some("#008800"));
        assert_eq!(path.attribute("stroke"), Some("#ffffff"));
        assert!(
            (path
                .attribute("fill-opacity")
                .unwrap()
                .parse::<f64>()
                .unwrap()
                - 136. / 255.)
                .abs()
                < 0.00001
        );
        assert!(text.contains(r#"stop-opacity="0"#));
        assert!(text.contains(r##"fill="#ff0000""##));
    }
}
