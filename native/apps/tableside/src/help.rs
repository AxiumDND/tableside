//! In-app guidance shared with the original Tableside help panel.

use std::sync::OnceLock;

use super::*;

#[derive(serde::Deserialize)]
struct Section {
    title: String,
    blocks: Vec<Block>,
}

#[derive(serde::Deserialize)]
struct Block {
    kind: String,
    text: String,
}

fn sections() -> &'static [Section] {
    static DATA: OnceLock<Vec<Section>> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("help.json")).expect("bundled help"))
}

fn layout(ui: &egui::Ui, text: &str, muted: bool, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = if muted {
        theme::muted()
    } else {
        ui.visuals().text_color()
    };
    let mut rest = text;
    while !rest.is_empty() {
        let next = match (rest.find('`'), rest.find("**")) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let Some(start) = next else {
            job.append(rest, 0.0, egui::TextFormat::simple(font.clone(), color));
            break;
        };
        let delimiter = if rest[start..].starts_with('`') {
            "`"
        } else {
            "**"
        };
        let content_start = start + delimiter.len();
        let Some(end) = rest[content_start..].find(delimiter) else {
            job.append(rest, 0.0, egui::TextFormat::simple(font.clone(), color));
            break;
        };
        job.append(
            &rest[..start],
            0.0,
            egui::TextFormat::simple(font.clone(), color),
        );
        let format = if delimiter == "`" {
            egui::TextFormat::simple(
                egui::FontId::monospace((font.size - 1.0).max(10.0)),
                theme::gold(),
            )
        } else {
            egui::TextFormat::simple(
                egui::FontId::new(font.size, theme::bold()),
                theme::bold_text(),
            )
        };
        job.append(&rest[content_start..content_start + end], 0.0, format);
        rest = &rest[content_start + end + delimiter.len()..];
    }
    job
}

pub(super) fn draw(ui: &mut egui::Ui, title: &str) {
    let Some(section) = sections().iter().find(|s| s.title == title) else {
        return;
    };
    for block in &section.blocks {
        match block.kind.as_str() {
            "heading" => {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(block.text.to_uppercase())
                        .small()
                        .family(theme::bold())
                        .color(theme::gold()),
                );
            }
            "paragraph" | "muted" => {
                let job = layout(ui, &block.text, block.kind == "muted", ui.available_width());
                ui.add(egui::Label::new(job).wrap());
            }
            marker => {
                ui.horizontal_top(|ui| {
                    ui.label(if marker == "bullet" { "•" } else { marker });
                    let job = layout(ui, &block.text, false, ui.available_width());
                    ui.add(egui::Label::new(job).wrap());
                });
            }
        }
        ui.add_space(3.0);
    }
}

pub(super) fn draw_additional(ui: &mut egui::Ui) {
    for title in [
        "Layout & player screen",
        "Music & sound",
        "Files, notes & maps",
        "Combat & game night sheets",
        "Lookup",
        "Dice & shortcuts",
    ] {
        egui::CollapsingHeader::new(title)
            .default_open(false)
            .show(ui, |ui| draw(ui, title));
    }
}

pub(super) fn footer(ui: &mut egui::Ui) {
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.small("Built by one GM.");
        ui.hyperlink_to("tableside.gm@gmail.com", "mailto:tableside.gm@gmail.com");
        ui.small("If it helped at your table, you can");
        ui.hyperlink_to("buy me a coffee", "https://ko-fi.com/tablesidegm");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_all_help_sections() {
        let titles: Vec<_> = sections().iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Quick start",
                "Layout & player screen",
                "Music & sound",
                "Files, notes & maps",
                "Combat & game night sheets",
                "Lookup",
                "Dice & shortcuts"
            ]
        );
        for section in sections() {
            assert!(section.blocks.len() >= 3);
            assert!(section.blocks.iter().all(|b| !b.text.trim().is_empty()));
        }
    }
}
