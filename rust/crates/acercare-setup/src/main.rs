#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Bộ cài đặt AcerCare — một file .exe duy nhất, đã nhúng sẵn ứng dụng.

include!(concat!(env!("OUT_DIR"), "/payload.rs"));

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText};

const BG: Color32 = Color32::from_rgb(9, 10, 12);
const CARD: Color32 = Color32::from_rgb(23, 25, 30);
const TEXT: Color32 = Color32::from_rgb(242, 244, 247);
const SUB: Color32 = Color32::from_rgb(148, 154, 163);
const ACCENT: Color32 = Color32::from_rgb(10, 132, 255);
const GREEN: Color32 = Color32::from_rgb(48, 209, 88);
const RED: Color32 = Color32::from_rgb(255, 69, 58);

const VERSION: &str = env!("CARGO_PKG_VERSION");

enum Step {
    Ready,
    Working(String),
    Done,
    Failed(String),
}

struct Setup {
    step: Step,
    autostart: bool,
    already: bool,
}

impl Setup {
    fn new() -> Self {
        Self {
            step: Step::Ready,
            autostart: true,
            already: acerbat_core::deploy::installed_exe().exists(),
        }
    }

    fn do_install(&mut self) {
        self.step = Step::Working("Đang ghi tệp…".into());
        let bytes = PAYLOAD;
        if bytes.is_empty() {
            self.step = Step::Failed(
                "Bộ cài không có dữ liệu. Hãy build bằng build.ps1 để nhúng ứng dụng.".into(),
            );
            return;
        }

        match acerbat_core::deploy::install_from(bytes, VERSION) {
            Ok(_) => {
                if self.autostart {
                    let _ = acerbat_core::deploy::set_task(true);
                }
                self.step = Step::Done;
            }
            Err(e) => self.step = Step::Failed(format!("{e:#}")),
        }
    }
}

/// Nhúng Noto Sans vào app: font mặc định của egui thiếu dấu tiếng Việt.
fn install_fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    defs.font_data.insert(
        "NotoSans".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../../../assets/NotoSans-Regular.ttf"))),
    );
    defs.font_data.insert(
        "NotoSansBold".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../../../assets/NotoSans-Bold.ttf"))),
    );
    defs.families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "NotoSans".to_owned());
    defs.families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "NotoSans".to_owned());
    ctx.set_fonts(defs);
}

fn style(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut s = (*ctx.style()).clone();
    s.visuals = egui::Visuals::dark();
    s.visuals.panel_fill = BG;
    s.visuals.window_fill = BG;
    s.visuals.override_text_color = Some(TEXT);
    s.spacing.item_spacing = egui::vec2(8.0, 8.0);
    s.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(13.5),
    );
    ctx.set_style(s);
}

impl eframe::App for Setup {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut install = false;
        let mut launch = false;
        let mut close = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG).inner_margin(24.0))
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("AcerCare").size(30.0).strong());
                ui.label(
                    RichText::new("Thay thế Acer Care Center · kiểm tra, bảo trì, chẩn đoán")
                        .size(11.5)
                        .color(SUB),
                );
                ui.add_space(18.0);

                egui::Frame::NONE
                    .fill(CARD)
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        row(ui, "Phiên bản", VERSION);
                        row(
                            ui,
                            "Kích thước",
                            &format!("{:.1} MB", PAYLOAD.len() as f64 / 1024.0 / 1024.0),
                        );
                        row(ui, "Thư mục cài", acerbat_core::deploy::APP_DIR);
                        row(ui, "Yêu cầu", "Windows 10/11 x64");
                    });
                ui.add_space(14.0);

                match &self.step {
                    Step::Ready => {
                        if self.already {
                            ui.label(
                                RichText::new("AcerCare đã được cài trên máy này.")
                                    .size(12.0)
                                    .color(SUB),
                            );
                            ui.add_space(8.0);
                        }
                        ui.checkbox(
                            &mut self.autostart,
                            RichText::new("Tự áp lại giới hạn sạc sau khi đăng nhập").size(12.0),
                        );
                        ui.add_space(10.0);

                        let label = if self.already {
                            "Cài đặt lại"
                        } else {
                            "Cài đặt"
                        };
                        if big_button(ui, label).clicked() {
                            install = true;
                        }
                    }
                    Step::Working(msg) => {
                        ui.label(RichText::new(msg).size(12.0).color(SUB));
                        ui.add_space(10.0);
                        ui.add(egui::ProgressBar::new(0.6).desired_width(f32::INFINITY));
                    }
                    Step::Done => {
                        ui.label(
                            RichText::new("Cài đặt hoàn tất")
                                .size(16.0)
                                .strong()
                                .color(GREEN),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Mở AcerCare từ Start Menu. Lần đầu chạy sẽ hỏi quyền Administrator.",
                            )
                            .size(11.5)
                            .color(SUB),
                        );
                        ui.add_space(12.0);
                        if big_button(ui, "Mở AcerCare").clicked() {
                            launch = true;
                        }
                        ui.add_space(6.0);
                        if ui.button("Đóng").clicked() {
                            close = true;
                        }
                    }
                    Step::Failed(e) => {
                        ui.label(RichText::new("Cài đặt thất bại").size(15.0).strong().color(RED));
                        ui.add_space(4.0);
                        ui.label(RichText::new(e).size(11.0).color(SUB));
                        ui.add_space(12.0);
                        if ui.button("Đóng").clicked() {
                            close = true;
                        }
                    }
                }

                ui.add_space(16.0);
                ui.label(
                    RichText::new(
                        "Không cần cài .NET, WebView2 hay VC++ Redistributable. Một file duy nhất.",
                    )
                    .size(10.5)
                    .color(SUB),
                );
            });

        if install {
            self.do_install();
            ctx.request_repaint();
        }
        if launch {
            acerbat_core::deploy::launch_installed();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(SUB));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).size(12.0).color(TEXT));
        });
    });
    ui.add_space(4.0);
}

fn big_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let size = egui::vec2(ui.available_width(), 42.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let hover = resp.hovered();
    let fill = if hover {
        Color32::from_rgb(30, 145, 255)
    } else {
        ACCENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(12), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(14.5),
        Color32::WHITE,
    );
    resp
}

fn main() -> eframe::Result<()> {
    // Cài đặt im lặng: AcerCareSetup.exe /S
    if std::env::args().any(|a| a.eq_ignore_ascii_case("/s") || a == "--silent") {
        if !PAYLOAD.is_empty() {
            let _ = acerbat_core::deploy::install_from(PAYLOAD, VERSION);
            let _ = acerbat_core::deploy::set_task(true);
        }
        std::process::exit(0);
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 520.0])
            .with_resizable(false)
            .with_title("Cài đặt AcerCare"),
        ..Default::default()
    };

    eframe::run_native(
        "AcerCareSetup",
        options,
        Box::new(|cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(Setup::new()))
        }),
    )
}
