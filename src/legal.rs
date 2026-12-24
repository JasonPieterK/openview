//! The legal pages inside the app, read from the website's own files so both say the same.

use super::*;

const PAGES: [(&str, &str); 3] = [
    ("One-click and automatic orders", include_str!("../site/one-click/index.html")),
    ("Terms of use", include_str!("../site/terms/index.html")),
    ("Privacy", include_str!("../site/privacy/index.html")),
];
const LICENCES: &str = include_str!("../assets/licenses.txt");

/// The words of one of our own simple pages.
fn words(html: &str) -> String {
    let body = html.split_once("<body>").map_or(html, |b| b.1);
    let body = body.split("</body>").next().unwrap_or(body).replace("<li>", "• ");
    let (mut out, mut tag) = (String::new(), false);
    for c in body.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    // The first line is the link back to the site.
    out.lines().skip_while(|l| l.trim().is_empty() || l.trim() == "OpenView").map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n\n").replace("&amp;", "&")
}

impl App {
    pub(super) fn legal_page(&mut self, ui: &mut egui::Ui) {
        ui.label("Trading is risky: you can lose money. Nothing in OpenView is financial advice.");
        for (title, html) in PAGES {
            egui::CollapsingHeader::new(title).show(ui, |ui| ui.label(words(html)));
        }
        // Long, so only the lines in view are laid out.
        egui::CollapsingHeader::new("Open-source licences").show(ui, |ui| {
            let lines: Vec<&str> = LICENCES.lines().collect();
            let height = ui.text_style_height(&egui::TextStyle::Small);
            egui::ScrollArea::vertical().id_salt("licences").max_height(320.0).show_rows(ui, height, lines.len(), |ui, rows| {
                for line in &lines[rows] {
                    ui.add(egui::Label::new(RichText::new(*line).small()).extend());
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pages_become_plain_words() {
        for (title, html) in super::PAGES {
            let text = super::words(html);
            assert!(text.len() > 500 && !text.contains('<') && !text.contains("font:"), "{title}: {text}");
        }
    }
}
