#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! AcerCare — bố cục Acer Care Center gốc + phong cách liquid glass.

mod install;

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use acerbat_core::diag::{self, Check, Level};
use acerbat_core::maint::{self, CleanTarget};
use acerbat_core::startup::{self, StartupItem};
use acerbat_core::sysinfo::{self, DeviceInfo};
use acerbat_core::model::FeatureState;
use acerbat_core::{Backend, Snapshot};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, RichText, Shadow, Stroke, TextStyle,
};

// -------------------------------------------------------------- liquid glass

const GLASS: u8 = 165;
const GLASS_SIDE: u8 = 132;
fn border() -> Color32 { Color32::from_white_alpha(225) }
fn hair_color() -> Color32 { Color32::from_black_alpha(28) }

const TEXT: Color32 = Color32::from_rgb(24, 28, 34);
const SUB: Color32 = Color32::from_rgb(88, 98, 110);
const GREEN: Color32 = Color32::from_rgb(38, 158, 74);
const AMBER: Color32 = Color32::from_rgb(198, 138, 12);
const RED: Color32 = Color32::from_rgb(206, 60, 54);
const BLUE: Color32 = Color32::from_rgb(10, 116, 230);

fn glass(pad: i8, radius: u8, alpha: u8) -> egui::Frame {
    egui::Frame::NONE
        .fill(Color32::from_white_alpha(alpha))
        .corner_radius(CornerRadius::same(radius))
        .stroke(Stroke::new(1.0_f32, border()))
        .shadow(Shadow {
            offset: [0, 8],
            blur: 26,
            spread: 0,
            color: Color32::from_black_alpha(34),
        })
        .inner_margin(pad)
}

/// Nền gradient + hai vầng sáng mềm — lớp nền cho kính mờ.
fn backdrop(ctx: &egui::Context) {
    use eframe::egui::epaint::Mesh;

    let r = ctx.screen_rect();
    let p = ctx.layer_painter(egui::LayerId::background());

    let mut mesh = Mesh::default();
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(r.left_top(), Color32::from_rgb(233, 240, 251));
    mesh.colored_vertex(r.right_top(), Color32::from_rgb(221, 232, 248));
    mesh.colored_vertex(r.right_bottom(), Color32::from_rgb(209, 222, 242));
    mesh.colored_vertex(r.left_bottom(), Color32::from_rgb(228, 237, 250));
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
    p.add(egui::Shape::mesh(mesh));

    for (center, tint, radius) in [
        (r.left_top() + r.size() * 0.18, Color32::from_rgb(120, 170, 255), 260.0),
        (r.right_bottom() - r.size() * 0.12, Color32::from_rgb(186, 150, 255), 220.0),
    ] {
        for i in (0..22).rev() {
            let t = i as f32 / 22.0;
            let rad = radius * t;
            let a = (9.0 * (1.0 - t)) as u8;
            let c = Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), a);
            p.circle_filled(center, rad, c);
        }
    }
}

// ------------------------------------------------------------------ dữ liệu

struct ScanResult {
    info: DeviceInfo,
    checks: Vec<Check>,
    score: u32,
    clean: Vec<CleanTarget>,
    drivers: Vec<(String, String, String)>,
    problems: Vec<(String, u32)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Nav {
    MySystem,
    Checkup,
    Tuneup,
    Update,
    Support,
    Recovery,
}

impl Nav {
    const ALL: [Nav; 6] = [
        Nav::MySystem,
        Nav::Checkup,
        Nav::Tuneup,
        Nav::Update,
        Nav::Support,
        Nav::Recovery,
    ];

    fn label(self) -> &'static str {
        match self {
            Nav::MySystem => "My System",
            Nav::Checkup => "Checkup",
            Nav::Tuneup => "Tuneup",
            Nav::Update => "Update",
            Nav::Support => "Support",
            Nav::Recovery => "Recovery Management",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Nav::MySystem => "System",
            Nav::Checkup => "Check",
            Nav::Tuneup => "Tune",
            Nav::Update => "Update",
            Nav::Support => "Support",
            Nav::Recovery => "Recovery",
        }
    }
}

struct App {
    nav: Nav,
    sys_tab: usize,
    tune_tab: usize,
    backend: Option<Backend>,
    snap: Option<Snapshot>,
    scan: Option<ScanResult>,
    rx: Option<Receiver<ScanResult>>,
    scanning: bool,
    startup: Vec<StartupItem>,
    error: Option<String>,
    toast: Option<(String, bool, Instant)>,
    last_refresh: Instant,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        style(ctx);

        let mut app = Self {
            nav: Nav::MySystem,
            sys_tab: 0,
            tune_tab: 0,
            backend: None,
            snap: None,
            scan: None,
            rx: None,
            scanning: false,
            startup: Vec::new(),
            error: None,
            toast: None,
            last_refresh: Instant::now() - Duration::from_secs(30),
        };
        app.refresh_battery();
        app.start_scan();
        app.load_startup();
        app
    }

    fn toast(&mut self, msg: impl Into<String>, err: bool) {
        self.toast = Some((msg.into(), err, Instant::now()));
    }

    fn load_startup(&mut self) {
        self.startup = startup::list();
    }

    fn refresh_battery(&mut self) {
        self.last_refresh = Instant::now();
        if self.backend.is_none() {
            match Backend::open(Default::default()) {
                Ok(b) => self.backend = Some(b),
                Err(e) => {
                    self.error = Some(format!("{e:#}"));
                    self.snap = None;
                    return;
                }
            }
        }
        match self.backend.as_ref().map(|b| b.snapshot()) {
            Some(Ok(s)) => {
                self.snap = Some(s);
                self.error = None;
            }
            Some(Err(e)) => {
                self.error = Some(format!("{e:#}"));
                self.snap = None;
            }
            None => {}
        }
    }

    fn start_scan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let caps = self.snap.map(|s| s.caps);

        std::thread::spawn(move || {
            let info = sysinfo::collect();
            let checks = diag::run(&info, caps.as_ref());
            let score = diag::score(&checks);
            let clean = maint::scan();
            let problems = sysinfo::problem_devices();
            let drivers = sysinfo::installed_drivers();
            let _ = tx.send(ScanResult {
                info,
                checks,
                score,
                clean,
                drivers,
                problems,
            });
        });
    }

    fn poll_scan(&mut self) {
        let Some(rx) = self.rx.take() else { return };
        match rx.try_recv() {
            Ok(r) => {
                self.scan = Some(r);
                self.scanning = false;
            }
            Err(mpsc::TryRecvError::Empty) => self.rx = Some(rx),
            Err(mpsc::TryRecvError::Disconnected) => self.scanning = false,
        }
    }

    fn set_health(&mut self, on: bool) {
        let Some(b) = self.backend.as_ref() else { return };
        match b.set_health_mode(on) {
            Ok(()) => {
                let mut st = acerbat_core::policy::load();
                st.health_mode = Some(on);
                st.touch();
                let _ = acerbat_core::policy::save(&st);
                self.toast(if on { "Đã bật giới hạn sạc 80%" } else { "Đã tắt giới hạn sạc" }, false);
            }
            Err(e) => self.toast(format!("{e:#}"), true),
        }
        self.refresh_battery();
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
    s.visuals = egui::Visuals::light();
    s.visuals.panel_fill = Color32::TRANSPARENT;
    s.visuals.window_fill = Color32::TRANSPARENT;
    s.visuals.extreme_bg_color = Color32::from_white_alpha(120);
    s.visuals.override_text_color = Some(TEXT);
    s.spacing.item_spacing = egui::vec2(8.0, 6.0);
    s.spacing.button_padding = egui::vec2(10.0, 5.0);
    s.text_styles.insert(TextStyle::Body, FontId::proportional(13.0));
    s.text_styles
        .insert(TextStyle::Button, FontId::proportional(12.5));
    s.text_styles
        .insert(TextStyle::Small, FontId::proportional(10.5));
    ctx.set_style(s);
}

// -------------------------------------------------------------- thành phần

fn hair(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(0), hair_color());
}

fn kv(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized([150.0, 0.0], egui::Label::new(RichText::new(key).size(12.5).color(SUB)));
        ui.label(RichText::new(value).size(12.5).color(TEXT));
    });
    ui.add_space(5.0);
}

fn group_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(4.0, 14.0), egui::Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(2), GREEN);
        ui.add_space(6.0);
        ui.label(RichText::new(title).size(13.5).strong().color(TEXT));
        ui.add_space(4.0);
    });
    hair(ui);
    ui.add_space(6.0);
}

fn tabs(ui: &mut egui::Ui, labels: &[&str], active: usize) -> Option<usize> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        for (i, label) in labels.iter().enumerate() {
            let b = egui::Button::new(
                RichText::new(*label)
                    .size(12.5)
                    .color(if i == active { GREEN } else { SUB }),
            )
            .frame(false);
            let r = ui.add(b);
            if i == active {
                let line = egui::Rect::from_min_size(
                    egui::pos2(r.rect.min.x + 2.0, r.rect.max.y - 1.0),
                    egui::vec2(r.rect.width() - 4.0, 2.0),
                );
                ui.painter().rect_filled(line, CornerRadius::same(1), GREEN);
            }
            if r.clicked() {
                chosen = Some(i);
            }
            ui.add_space(14.0);
        }
    });
    hair(ui);
    ui.add_space(10.0);
    chosen
}

fn icon_button(ui: &mut egui::Ui, glyph: &str, title: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    let fill = if resp.hovered() {
        Color32::from_white_alpha(150)
    } else {
        Color32::from_white_alpha(80)
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(12), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(12.0),
        SUB,
    );
    resp.on_hover_text(title).clicked()
}

fn open_url(url: &str) {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    unsafe {
        let s = HSTRING::from(url);
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            &s,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

// ------------------------------------------------------------------ khung

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        backdrop(ctx);
        self.poll_scan();

        if self.last_refresh.elapsed() > Duration::from_secs(3) {
            self.refresh_battery();
        }
        ctx.request_repaint_after(Duration::from_millis(500));

        let narrow = ctx.screen_rect().width() < 700.0;
        let mut nav_choice = None;

        // ---- Header
        egui::TopBottomPanel::top("chrome")
            .exact_height(54.0)
            .frame(glass(10, 0, GLASS_SIDE))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if icon_button(ui, "‹", "Trang trước") {
                        nav_choice = Some(Nav::MySystem);
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("Acer Care Center").size(18.0).strong().color(TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, "×", "Đóng") {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if icon_button(ui, "i", "Thông tin") {
                            self.toast("AcerCare 1.0 · thay thế Acer Care Center", false);
                        }
                        if icon_button(ui, "⚙", "Cài đặt") {
                            nav_choice = Some(Nav::Tuneup);
                        }
                        if icon_button(ui, "♪", "Thông báo") {
                            self.toast("Không có thông báo mới", false);
                        }
                    });
                });
            });

        // ---- Sidebar (desktop) / thanh ngang (hẹp)
        if !narrow {
            egui::SidePanel::left("nav")
                .exact_width(170.0)
                .resizable(false)
                .frame(glass(8, 0, GLASS_SIDE))
                .show(ctx, |ui| {
                    ui.add_space(10.0);
                    for item in Nav::ALL {
                        let sel = item == self.nav;
                        let b = egui::Button::new(
                            RichText::new(item.label())
                                .size(12.5)
                                .color(if sel { GREEN } else { SUB })
                                .strong(),
                        )
                        .frame(false)
                        .fill(if sel {
                            Color32::from_white_alpha(170)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .min_size(egui::vec2(150.0, 32.0));
                        if ui.add(b).clicked() {
                            nav_choice = Some(item);
                        }
                        ui.add_space(6.0);
                    }
                });
        } else {
            egui::TopBottomPanel::top("navh")
                .exact_height(44.0)
                .frame(glass(6, 0, GLASS_SIDE))
                .show(ctx, |ui| {
                    egui::ScrollArea::horizontal().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for item in Nav::ALL {
                                let sel = item == self.nav;
                                let b = egui::Button::new(
                                    RichText::new(item.short())
                                        .size(11.5)
                                        .color(if sel { GREEN } else { SUB }),
                                )
                                .frame(false)
                                .fill(if sel {
                                    Color32::from_white_alpha(170)
                                } else {
                                    Color32::TRANSPARENT
                                });
                                if ui.add(b).clicked() {
                                    nav_choice = Some(item);
                                }
                            }
                        });
                    });
                });
        }

        if let Some(n) = nav_choice {
            self.nav = n;
        }

        // ---- Nội dung
        egui::CentralPanel::default()
            .frame(glass(16, 18, GLASS))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.banner(ui);
                        if self.error.is_some() {
                            self.blocked(ui);
                            return;
                        }
                        match self.nav {
                            Nav::MySystem => self.page_system(ui),
                            Nav::Checkup => self.page_checkup(ui),
                            Nav::Tuneup => self.page_tuneup(ui),
                            Nav::Update => self.page_update(ui),
                            Nav::Support => self.page_support(ui),
                            Nav::Recovery => self.page_recovery(ui),
                        }
                    });
            });
    }
}

impl App {
    fn banner(&mut self, ui: &mut egui::Ui) {
        let Some((msg, err, at)) = self.toast.clone() else { return };
        if at.elapsed() >= Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        egui::Frame::NONE
            .fill(if err {
                Color32::from_rgb(255, 226, 224)
            } else {
                Color32::from_rgb(220, 246, 228)
            })
            .corner_radius(CornerRadius::same(8))
            .stroke(Stroke::new(
                1.0_f32,
                if err {
                    Color32::from_rgb(245, 180, 175)
                } else {
                    Color32::from_rgb(170, 225, 185)
                },
            ))
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(msg)
                        .size(12.0)
                        .color(if err { RED } else { GREEN }),
                );
            });
        ui.add_space(10.0);
    }

    fn blocked(&mut self, ui: &mut egui::Ui) {
        let err = self.error.clone().unwrap_or_default();
        ui.label(RichText::new("Không truy cập được phần cứng").size(15.0).strong().color(RED));
        ui.add_space(4.0);
        ui.label(RichText::new(err).size(11.5).color(SUB));
        ui.add_space(8.0);
        if ui.button("Thử lại").clicked() {
            self.backend = None;
            self.refresh_battery();
        }
    }

    // ------------------------------------------------------------ My System

    fn page_system(&mut self, ui: &mut egui::Ui) {
        let want = tabs(ui, &["Summary", "Hardware configuration"], self.sys_tab);
        if let Some(i) = want {
            self.sys_tab = i;
        }

        let Some(scan) = &self.scan else {
            ui.label(RichText::new("Đang đọc thông tin…").size(12.0).color(SUB));
            return;
        };
        let i = &scan.info;

        if self.sys_tab == 0 {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&i.model).size(17.0).strong().color(TEXT));
            });
            ui.add_space(4.0);
            kv(ui, "S/N:", &i.serial);
            kv(ui, "BIOS version:", &i.bios_version);
            kv(ui, "OS:", &format!("{} {}", i.os_name, i.os_arch));
            ui.add_space(10.0);
            hair(ui);
            ui.add_space(10.0);

            group_title(ui, "System");
            kv(ui, "Processor:", &i.cpu_name);
            kv(ui, "Memory:", &format!("{:.0} GB", i.ram_total_gb));
            kv(
                ui,
                "Hard drive:",
                &format!(
                    "{} {:.0} GB",
                    i.disks.first().map(|d| d.model.clone()).unwrap_or_default(),
                    i.disks.first().map(|d| d.total_gb).unwrap_or(0.0)
                ),
            );
            kv(
                ui,
                "Graphics device:",
                &i.gpus.first().cloned().unwrap_or_default(),
            );
            kv(ui, "Computer Name:", &i.hostname);
            kv(ui, "Workgroup:", &i.domain);
            kv(ui, "Network device 1:", &i.network);
        } else {
            group_title(ui, "CPU");
            kv(ui, "Processor:", &i.cpu_name);
            kv(ui, "Cores:", &i.cpu_cores.to_string());
            kv(ui, "L2 cache:", &format!("{} KB", i.cpu_l2_kb));
            kv(ui, "L3 cache:", &format!("{} KB", i.cpu_l3_kb));
            ui.add_space(8.0);

            group_title(ui, "Memory");
            kv(ui, "Memory:", &format!("{:.0} GB", i.ram_total_gb));
            kv(ui, "Memory type:", &i.mem_type);
            kv(ui, "Slots:", &i.ram_modules.join(" · "));
            ui.add_space(8.0);

            group_title(ui, "Drives");
            for d in &i.disks {
                kv(
                    ui,
                    "Hard drive:",
                    &format!("{} {:.0} GB", d.model, d.total_gb),
                );
                kv(ui, "Type:", if d.kind.is_empty() { "—" } else { &d.kind });
                ui.add_space(4.0);
            }
        }
    }

    // -------------------------------------------------------------- Checkup

    fn page_checkup(&mut self, ui: &mut egui::Ui) {
        let mut rescan = false;
        let caps = self.snap.map(|x| x.caps);
        let mut want_health = None;
        ui.horizontal(|ui| {
            if ui.button("Quét lại").clicked() {
                rescan = true;
            }
            if self.scanning {
                ui.label(RichText::new("đang kiểm tra…").size(11.0).color(SUB));
            }
        });
        ui.add_space(10.0);

        if let Some(scan) = &self.scan {
            ui.label(RichText::new(format!("Điểm sức khoẻ: {}", scan.score)).size(12.0).color(GREEN));
            ui.add_space(8.0);
            for c in scan.checks.iter() {
                let good = matches!(c.level, Level::Ok);
                let warn = matches!(c.level, Level::Warn);
                let status = if good {
                    ("Tốt", GREEN)
                } else if warn {
                    ("Cần chú ý", AMBER)
                } else if c.level == Level::Bad {
                    ("Có vấn đề", RED)
                } else {
                    ("Không áp dụng", BLUE)
                };

                egui::Frame::NONE
                    .fill(Color32::from_white_alpha(90))
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0_f32, Color32::from_black_alpha(18)))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, CornerRadius::same(9), status.1);
                            ui.painter().text(
                                r.center(),
                                egui::Align2::CENTER_CENTER,
                                &c.title.chars().next().unwrap_or(',').to_string(),
                                FontId::proportional(18.0),
                                Color32::WHITE,
                            );
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&c.title).size(13.5).strong().color(TEXT));
                                ui.label(
                                    RichText::new(format!("Trạng thái: {}", status.0))
                                        .size(11.5)
                                        .color(status.1),
                                );
                                ui.label(
                                    RichText::new(&c.detail).size(11.0).color(SUB),
                                );
                                ui.label(RichText::new("Lần kiểm tra: bây giờ").size(10.5).color(SUB));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if c.title == "Pin" {
                                    if let Some(cap) = caps {
                                        if cap.health_mode != FeatureState::Unsupported {
                                            let on = cap.health_mode.is_on();
                                            let label = if on { "Tắt giới hạn 80%" } else { "Bật giới hạn 80%" };
                                            if ui.button(label).clicked() {
                                                want_health = Some(!on);
                                            }
                                        }
                                    }
                                }
                                if ui.button("Kiểm tra").clicked() {
                                    rescan = true;
                                }
                            });
                        });
                    });
                ui.add_space(8.0);
            }
        }

        if let Some(on) = want_health {
            self.set_health(on);
        }
        if rescan {
            self.start_scan();
        }
    }

    // --------------------------------------------------------------- Tuneup

    fn page_tuneup(&mut self, ui: &mut egui::Ui) {
        let want = tabs(
            ui,
            &[
                "Startup Applications",
                "Delete junk files",
                "Disk Cleaner",
                "Disk Defrag",
            ],
            self.tune_tab,
        );
        if let Some(i) = want {
            self.tune_tab = i;
        }

        match self.tune_tab {
            0 => self.tune_startup(ui),
            1 => self.tune_junk(ui),
            2 => {
                ui.label(
                    RichText::new("Disk Cleaner chuẩn của Windows.").size(12.5).color(TEXT),
                );
                ui.add_space(8.0);
                if ui.button("Mở Disk Cleanup").clicked() {
                    open_url("cleanmgr");
                }
            }
            _ => {
                ui.label(
                    RichText::new("Tối ưu ổ đĩa bằng công cụ của Windows.")
                        .size(12.5)
                        .color(TEXT),
                );
                ui.add_space(8.0);
                if ui.button("Mở Optimize Drives").clicked() {
                    open_url("dfrgui");
                }
            }
        }
    }

    fn tune_startup(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("How does this work?").size(11.5).color(BLUE));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Làm mới danh sách").clicked() {
                    self.load_startup();
                }
            });
        });
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            if ui.button("Restore").clicked() {
                for it in &self.startup {
                    let _ = startup::set_enabled(it, true);
                }
                self.load_startup();
                self.toast("Đã bật lại tất cả", false);
            }
            if ui.button("Optimize").clicked() {
                self.toast("Không có khuyến nghị tự động cho máy này", false);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new("Boot time impact: Low")
                        .size(11.0)
                        .color(GREEN),
                );
            });
        });
        ui.add_space(10.0);
        hair(ui);
        ui.add_space(4.0);

        let id_salt = self.startup.len();
        let mut changed: Option<(usize, bool)> = None;

        egui::ScrollArea::vertical()
            .max_height(300.0)
            .id_salt("startup")
            .show(ui, |ui| {
                for (n, item) in self.startup.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 0.0],
                            egui::Label::new(RichText::new(&item.name).size(12.0).color(TEXT)),
                        );
                        ui.add_sized(
                            [90.0, 0.0],
                            egui::Label::new(RichText::new("None").size(11.5).color(SUB)),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut on = item.enabled;
                            let label = if on { "Bật" } else { "Tắt" };
                            egui::ComboBox::from_id_salt((id_salt, n))
                                .selected_text(label)
                                .show_ui(ui, |ui| {
                                    if ui.selectable_value(&mut on, true, "Bật").changed() {
                                        changed = Some((n, on));
                                    }
                                    if ui.selectable_value(&mut on, false, "Tắt").changed() {
                                        changed = Some((n, on));
                                    }
                                });
                        });
                    });
                    ui.label(RichText::new(&item.command).size(10.0).color(SUB));
                    ui.add_space(3.0);
                    hair(ui);
                    ui.add_space(3.0);
                }
            });

        if let Some((n, on)) = changed {
            if let Some(item) = self.startup.get(n).cloned() {
                match startup::set_enabled(&item, on) {
                    Ok(()) => {
                        self.toast(format!("{}: {}", item.name, if on { "đã bật" } else { "đã tắt" }), false);
                        self.load_startup();
                    }
                    Err(e) => self.toast(format!("{e:#}"), true),
                }
            }
        }
    }

    fn tune_junk(&mut self, ui: &mut egui::Ui) {
        let targets: Vec<CleanTarget> = self
            .scan
            .as_ref()
            .map(|s| s.clean.clone())
            .unwrap_or_default();
        let total: f64 = targets.iter().map(|t| t.mb()).sum();
        ui.label(RichText::new(format!("Có thể xoá: {total:.0} MB")).size(13.0).strong());
        ui.add_space(8.0);

        let mut clean_one = None;
        let mut clean_all = false;
        for (n, t) in targets.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(&t.name).size(12.0));
                    ui.label(
                        RichText::new(format!("{:.0} MB · {} tệp", t.mb(), t.files))
                            .size(10.5)
                            .color(SUB),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if t.bytes > 0 && ui.button("Dọn").clicked() {
                        clean_one = Some(n);
                    }
                });
            });
            hair(ui);
            ui.add_space(4.0);
        }
        if ui.button("Dọn tất cả").clicked() {
            clean_all = true;
        }

        if let Some(n) = clean_one {
            if let Some(t) = targets.get(n) {
                let (freed, failed) = maint::clean(t);
                self.toast(
                    format!("Đã dọn {} MB ({failed} mục bị khoá)", freed / 1024 / 1024),
                    false,
                );
                self.start_scan();
            }
        }
        if clean_all {
            let mut freed = 0u64;
            for t in &targets {
                freed += maint::clean(t).0;
            }
            self.toast(format!("Đã dọn {} MB", freed / 1024 / 1024), false);
            self.start_scan();
        }
    }

    // --------------------------------------------------------------- Update

    fn page_update(&mut self, ui: &mut egui::Ui) {
        let (count, bad, problems) = match &self.scan {
            Some(s) => (
                s.drivers.len(),
                s.problems.len(),
                s.problems
                    .iter()
                    .take(6)
                    .map(|(n, c)| format!("{n} — mã {c}"))
                    .collect::<Vec<_>>(),
            ),
            None => (0, 0, Vec::new()),
        };

        ui.label(
            RichText::new(format!("{count} driver đã cài · {bad} thiết bị báo lỗi"))
                .size(13.0)
                .strong(),
        );
        ui.add_space(8.0);
        for p in &problems {
            ui.label(RichText::new(p).size(11.5).color(RED));
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "AcerCare kiểm tra trạng thái driver cục bộ. Bản cập nhật được phân phối qua Windows Update.",
            )
            .size(11.5)
            .color(SUB),
        );
        ui.add_space(8.0);
        if ui.button("Mở Windows Update").clicked() {
            open_url("ms-settings:windowsupdate");
        }
    }

    // --------------------------------------------------------------- Support

    fn page_support(&mut self, ui: &mut egui::Ui) {
        let (model, serial) = match &self.scan {
            Some(s) => (s.info.model.clone(), s.info.serial.clone()),
            None => (String::new(), String::new()),
        };
        kv(ui, "Model:", &model);
        kv(ui, "Serial:", &serial);
        ui.add_space(10.0);
        ui.label(
            RichText::new("Hỗ trợ và bảo hành do Acer cung cấp. AcerCare không gửi dữ liệu của bạn đi đâu.")
                .size(11.5)
                .color(SUB),
        );
        ui.add_space(8.0);
        if ui.button("Mở trang hỗ trợ Acer").clicked() {
            open_url("https://www.acer.com/worldwide/support/");
        }
    }

    // -------------------------------------------------------------- Recovery

    fn page_recovery(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Khôi phục hệ thống")
                .size(14.0)
                .strong()
                .color(TEXT),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "AcerCare không tạo image khôi phục — conditions đó cần bản dựng chính hãng theo serial máy. Các tuỳ chọn khôi phục của Windows vẫn dùng được.",
            )
            .size(11.5)
            .color(SUB),
        );
        ui.add_space(10.0);
        if ui.button("Mở Recovery Settings").clicked() {
            open_url("ms-settings:recovery");
        }
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--apply") => {
            install::headless_apply();
            std::process::exit(0);
        }
        Some("--uninstall") => {
            let _ = install::uninstall();
            std::process::exit(0);
        }
        _ => {}
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 620.0])
            .with_min_inner_size([420.0, 520.0])
            .with_title("Acer Care Center"),
        ..Default::default()
    };

    eframe::run_native(
        "Acer Care Center",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}
