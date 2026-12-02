//! Which characters used by the UI are missing from egui's built-in fonts.
fn main() {
    let mut chars: Vec<char> = Vec::new();
    for f in std::fs::read_dir("src").unwrap().flatten() {
        for ch in std::fs::read_to_string(f.path()).unwrap().chars() {
            if (ch as u32) > 127 && !chars.contains(&ch) {
                chars.push(ch);
            }
        }
    }
    let ctx = eframe::egui::Context::default();
    let _ = ctx.run(Default::default(), |_| {});
    let missing: String = ctx.fonts_mut(|f| chars.iter().filter(|c| !f.has_glyphs(&eframe::egui::FontId::proportional(14.0), &c.to_string())).collect());
    println!("checked {} characters; missing: {missing}", chars.len());
}
