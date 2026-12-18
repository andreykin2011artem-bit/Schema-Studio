use crate::db::{self, Login, Model, Table};
mod services;
mod studio;
use eframe::egui::{self, *};
use std::{
    collections::BTreeSet,
    sync::mpsc::{self, Receiver},
};
use studio::Studio;
const BG: Color32 = Color32::from_rgb(12, 17, 27);
const PANEL: Color32 = Color32::from_rgb(18, 25, 39);
const CARD: Color32 = Color32::from_rgb(26, 36, 54);
const EDGE: Color32 = Color32::from_rgb(54, 71, 99);
const INK: Color32 = Color32::from_rgb(228, 235, 247);
const DIM: Color32 = Color32::from_rgb(173, 189, 213);
const MINT: Color32 = Color32::from_rgb(94, 231, 198);
const BLUE: Color32 = Color32::from_rgb(120, 178, 255);
const GOLD: Color32 = Color32::from_rgb(249, 198, 99);
const W: f32 = 282.;
const H: f32 = 40.;
const ROW: f32 = 28.;
fn height(t: &Table) -> f32 {
    H + ROW * t.columns.len() as f32 + 8.
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    } else {
        s.into()
    }
}
fn action(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(BG).strong())
        .fill(MINT)
        .min_size(vec2(126., 32.))
}
fn table_icon(p: &Painter, center: Pos2, z: f32, tint: Color32) {
    let rect = Rect::from_center_size(center, vec2(16., 14.) * z);
    let stroke = Stroke::new(1.4 * z, tint);
    p.rect_stroke(rect, 2., stroke, StrokeKind::Inside);
    p.line_segment(
        [
            rect.left_top() + vec2(0., 5.) * z,
            rect.right_top() + vec2(0., 5.) * z,
        ],
        stroke,
    );
    p.line_segment(
        [
            rect.left_top() + vec2(6., 5.) * z,
            rect.left_bottom() + vec2(6., 0.) * z,
        ],
        stroke,
    );
}
fn brand(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(34., 34.), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 9., MINT);
    let center = r.center();
    for sign in [-1., 1.] {
        let a = center + vec2(6., -7.) * sign;
        p.rect_filled(Rect::from_center_size(a, vec2(11., 8.)), 2., BG);
        p.line_segment([a, center + vec2(6., 0.) * sign], Stroke::new(2., BG));
    }
    p.line_segment(
        [center - vec2(7., 0.), center + vec2(7., 0.)],
        Stroke::new(2., BG),
    );
}
pub struct App {
    marks: std::collections::HashMap<(usize, Option<usize>), Color32>,
    services: services::Workspace,
    studio: Studio,
    tools_open: bool,
    collapsed: bool,
    fields_tab: bool,
    model: Model,
    login: Login,
    title: String,
    dialog: bool,
    pending: Option<Receiver<Result<Model, String>>>,
    error: String,
    schema: Option<String>,
    query: String,
    selected: Option<usize>,
    neighbors: bool,
    positions: Vec<Vec2>,
    pan: Vec2,
    zoom: f32,
    layout: bool,
    canvas_size: Vec2,
    auto_fit: bool,
    fit: bool,
    focus: Option<usize>,
}
impl Default for App {
    fn default() -> Self {
        Self {
            marks: Default::default(),
            services: Default::default(),
            studio: Studio::default(),
            tools_open: false,
            collapsed: false,
            fields_tab: false,
            model: db::demo(),
            login: Login::default(),
            title: "Демонстрация".into(),
            dialog: false,
            pending: None,
            error: String::new(),
            schema: None,
            query: String::new(),
            selected: None,
            neighbors: false,
            positions: vec![],
            pan: Vec2::ZERO,
            zoom: 1.,
            layout: true,
            canvas_size: Vec2::ZERO,
            auto_fit: true,
            fit: true,
            focus: None,
        }
    }
}
impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut v = Visuals::dark();
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.faint_bg_color = CARD;
        v.extreme_bg_color = BG;
        v.selection.bg_fill = Color32::from_rgb(36, 75, 87);
        v.override_text_color = Some(INK);
        v.widgets.inactive.bg_fill = EDGE;
        v.widgets.inactive.weak_bg_fill = CARD;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, EDGE);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(46, 65, 92);
        v.widgets.hovered.bg_stroke = Stroke::new(1., BLUE);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(31, 79, 84);
        v.widgets.active.bg_stroke = Stroke::new(1., MINT);
        v.hyperlink_color = MINT;
        v.interact_cursor = Some(CursorIcon::PointingHand);
        for style in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            style.corner_radius = CornerRadius::same(6);
        }
        cc.egui_ctx.set_visuals(v);
        cc.egui_ctx.style_mut(|s| {
            s.spacing.button_padding = vec2(11., 7.);
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(14.));
            s.text_styles
                .insert(TextStyle::Small, FontId::proportional(12.));
            s.spacing.item_spacing = vec2(7., 7.);
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(14.));
        });
        let mut app = Self::default();
        app.refresh_library();
        app
    }

    fn reset(&mut self) {
        self.query.clear();
        self.selected = None;
        self.neighbors = false;
        self.layout = true;
        self.fit = true;
        self.focus = None;
    }
    fn connection(&mut self, ctx: &Context) {
        if !self.dialog {
            return;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(model) => {
                            if self.capture_database(&model) {
                                self.dialog = false;
                                ctx.request_repaint();
                                return;
                            }
                            if self.studio.creating {
                                self.login.database = self.studio.database.clone();
                                self.studio.profile.clear();
                                self.studio.creating = false;
                                self.studio.note = "База и таблицы созданы".into();
                                self.dialog = false;
                                return;
                            }
                            self.studio.note.clear();
                            self.studio.design = false;
                            self.model = model;
                            self.title = if self.login.sqlite {
                                std::path::Path::new(&self.login.database)
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned()
                            } else {
                                format!("{} @ {}", self.login.database, self.login.host)
                            };
                            self.schema = None;
                            self.reset();
                            self.dialog = false;
                            return;
                        }
                        Err(e) => self.error = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.error = "Ошибка потока подключения".into()
                }
                _ => {}
            }
        }
        let idle = self.pending.is_none();
        let creating = self.studio.creating;
        let mut submit = std::mem::take(&mut self.studio.open_local) && self.login.sqlite;
        let mut close = false;
        let searching = ctx.memory(|m| m.has_focus(Id::new("connection-search")));
        egui::Modal::new(Id::new("login")).show(ctx, |ui| {
            ui.set_width(752.);
            let can_close = idle || !creating;
            ui.horizontal(|ui| {
                ui.heading(if creating {
                    "Создать новую базу PostgreSQL"
                } else {
                    "Подключения к базам данных"
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui
                        .add_enabled(
                            can_close,
                            Button::new(RichText::new("×").size(23.)).min_size(vec2(34., 32.)),
                        )
                        .on_hover_text("Закрыть (Esc)")
                        .on_disabled_hover_text("Дождитесь завершения создания базы")
                        .clicked()
                        || (can_close && ui.input(|i| i.key_pressed(Key::Escape)));
                });
            });
            ui.separator();
            let height = (ctx.screen_rect().height() - 190.).clamp(180., 490.);
            let mut ready = false;
            ui.add_enabled_ui(idle, |ui| {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(226., height),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(226.);
                            ui.set_height(height);
                            Frame::NONE
                                .fill(BG)
                                .corner_radius(6.)
                                .inner_margin(12.)
                                .show(ui, |ui| {
                                    ui.set_min_size(ui.available_size());
                                    self.connection_list(ui);
                                });
                        },
                    );
                    ui.add_space(6.);
                    ui.vertical(|ui| {
                        ui.set_width(500.);
                        ScrollArea::vertical()
                            .id_salt("connection-settings")
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                self.connection_settings(ui);
                                ready = self.connection_fields(ui, creating);
                            });
                    });
                });
            });
            ui.separator();
            if !self.error.is_empty() {
                ScrollArea::vertical()
                    .id_salt("connection-error")
                    .max_height(45.)
                    .show(ui, |ui| {
                        ui.colored_label(Color32::LIGHT_RED, &self.error);
                    });
            }
            ui.horizontal(|ui| {
                if idle {
                    self.profile_actions(ui);
                    if !self.studio.feedback.is_empty() {
                        ui.colored_label(MINT, &self.studio.feedback);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if creating {
                            "Создать БД и таблицы"
                        } else if self.login.sqlite {
                            "Открыть файл"
                        } else {
                            "Подключиться"
                        };
                        submit |= ui.add_enabled(ready, action(label)).clicked()
                            || (ready
                                && !creating
                                && !self.login.sqlite
                                && self.login.adapter.is_none()
                                && ui.input(|i| i.key_pressed(Key::Enter))
                                && !searching);
                        close |= ui.button("Отмена").clicked();
                    });
                } else {
                    ui.spinner();
                    ui.label(if creating {
                        "Создание базы и таблиц…"
                    } else {
                        "Чтение схемы…"
                    });
                }
            });
        });
        if close {
            self.pending = None;
            self.dialog = false;
            self.error.clear();
            self.login.password.clear();
            self.studio.trusted = false;
            return;
        }
        if idle && submit && self.dialog {
            self.error.clear();
            let login = self.login.clone();
            self.studio.trusted = false;
            let job = creating.then(|| (self.studio.database.clone(), self.model.clone()));
            self.login.password.clear();
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let c = ctx.clone();
            std::thread::spawn(move || {
                let result = match job {
                    Some((name, model)) => db::create(login, &name, &model),
                    None if login.sqlite => {
                        crate::sqlite::load(std::path::Path::new(&login.database))
                    }
                    None if login.adapter.is_some() => crate::plugins::connect(&login),
                    None => db::load(login),
                };
                let _ = tx.send(result);
                c.request_repaint();
            });
        }
    }

    fn connection_fields(&mut self, ui: &mut Ui, creating: bool) -> bool {
        let l = &mut self.login;
        let mut ready = true;
        if l.sqlite {
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut l.database)
                        .desired_width(323.)
                        .hint_text("Путь к файлу SQLite"),
                );
                if ui.button("Выбрать файл…").clicked() {
                    match crate::exchange::choose_sqlite() {
                        Ok(Some(p)) => l.database = p.display().to_string(),
                        Ok(None) => {}
                        Err(e) => self.error = e,
                    }
                }
            });
            ui.weak("Файл откроется только для чтения.");
        } else {
            Grid::new("fields").spacing([7., 7.]).show(ui, |ui| {
                for (name, field, secret) in [
                    ("Сервер", &mut l.host, false),
                    ("Порт", &mut l.port, false),
                    (
                        if creating {
                            "Служебная база"
                        } else {
                            "База данных"
                        },
                        &mut l.database,
                        false,
                    ),
                    ("Пользователь", &mut l.user, false),
                    ("Пароль", &mut l.password, true),
                ] {
                    ui.add_sized([121., 24.], Label::new(name).halign(Align::Min));
                    ui.add(
                        TextEdit::singleline(field)
                            .password(secret)
                            .desired_width(306.)
                            .min_size(vec2(306., 24.)),
                    );
                    ui.end_row();
                }
            });
            ui.checkbox(&mut self.studio.remember, "Запомнить пароль");
            ui.checkbox(&mut l.tls, "TLS с проверкой сертификата и имени сервера");
            if let Some(path) = &l.adapter {
                if let Some((_, m)) = self.studio.drivers.iter().find(|(p, _)| p == path) {
                    if m.dialect == "mongodb" {
                        ui.horizontal(|ui| {
                            ui.label("База авторизации");
                            ui.text_edit_singleline(&mut l.auth_source);
                        });
                        ui.checkbox(
                            &mut l.sample,
                            "Определить типы по первым 50 документам каждой коллекции",
                        );
                        ui.weak("По умолчанию только валидаторы коллекций. Выборка возвращает имена и типы верхнего уровня.");
                    }
                    ui.add(
                        Label::new(RichText::new(path.display().to_string()).small().color(DIM))
                            .truncate(),
                    )
                    .on_hover_text(path.display().to_string());
                    ui.colored_label(GOLD,format!("Адаптер {} получит данные подключения и запустится с правами вашей учётной записи.", m.name));
                    ui.checkbox(
                        &mut self.studio.trusted,
                        "Доверяю этому адаптеру и разрешаю передачу реквизитов",
                    );
                    ready = self.studio.trusted;
                } else {
                    ready = false;
                    ui.colored_label(GOLD, "Адаптер недоступен. Подключите его через «Плагины».");
                }
            }
            if creating {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Имя новой базы");
                    ui.text_edit_singleline(&mut self.studio.database);
                });
                ui.colored_label(
                    GOLD,
                    format!(
                        "{}:{}   ·   {} таблиц   ·   нужны права CREATEDB",
                        l.host,
                        l.port,
                        self.model.tables.len()
                    ),
                );
                ui.label(
                    "Существующая база не изменится. При ошибке может остаться пустая новая база.",
                );
            }
            if !l.tls {
                ui.colored_label(
                    GOLD,
                    "Без шифрования. Используйте только в доверенной сети.",
                );
            }
        }

        ready
    }
    fn visible(&self) -> Vec<usize> {
        let mut show: Vec<_> = self
            .model
            .tables
            .iter()
            .map(|t| self.schema.as_ref().is_none_or(|s| s == &t.schema))
            .collect();
        if self.neighbors
            && let Some(id) = self.selected
        {
            show.fill(false);
            show[id] = true;
            for l in &self.model.links {
                if l.from == id || l.to == id {
                    show[l.from] = true;
                    show[l.to] = true;
                }
            }
        }
        show.into_iter()
            .enumerate()
            .filter_map(|(i, b)| b.then_some(i))
            .collect()
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        ui.set_width(278.);
        ui.horizontal(|ui| {
            ui.label(RichText::new("База данных").size(17.).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(self.model.dialect.to_uppercase())
                        .size(12.)
                        .color(MINT),
                );
            });
        });
        ui.add_space(3.);
        let old = self.schema.clone();
        ComboBox::from_id_salt("schema")
            .width(274.)
            .selected_text(self.schema.as_deref().unwrap_or("Все схемы"))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.schema, None, "Все схемы");
                for name in self
                    .model
                    .tables
                    .iter()
                    .map(|t| &t.schema)
                    .collect::<BTreeSet<_>>()
                {
                    ui.selectable_value(&mut self.schema, Some(name.clone()), name);
                }
            });
        if old != self.schema {
            self.reset();
        }
        let mut jump = false;
        ui.horizontal(|ui| {
            let clear = !self.query.is_empty();
            let search = ui.add(
                TextEdit::singleline(&mut self.query)
                    .id(Id::new("table-search"))
                    .hint_text("Таблица или поле    ·    Ctrl+F")
                    .min_size(vec2(0., 26.))
                    .desired_width(if clear { 228. } else { 266. }),
            );
            jump = search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if clear && ui.button("×").on_hover_text("Очистить поиск").clicked() {
                self.query.clear();
            }
        });
        if ui
            .add_enabled(
                self.selected.is_some(),
                Checkbox::new(&mut self.neighbors, "Только связанные таблицы"),
            )
            .on_disabled_hover_text("Сначала выберите таблицу")
            .changed()
        {
            self.layout = true;
            self.fit = true;
        }
        ui.add_space(5.);
        let q = self.query.trim().to_lowercase();
        let ids = self.visible();
        let matches: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&i| {
                let t = &self.model.tables[i];
                q.is_empty()
                    || t.label().to_lowercase().contains(&q)
                    || t.comment.to_lowercase().contains(&q)
                    || t.columns.iter().any(|c| {
                        c.name.to_lowercase().contains(&q) || c.comment.to_lowercase().contains(&q)
                    })
            })
            .collect();
        if jump && let Some(&id) = matches.first() {
            self.selected = Some(id);
            self.focus = Some(id);
            if self.neighbors {
                self.layout = true;
            }
        }
        ui.label(
            RichText::new(format!("ТАБЛИЦЫ   {} / {}", matches.len(), ids.len()))
                .small()
                .color(DIM),
        );
        let available = ui.available_height();
        ScrollArea::vertical()
            .id_salt("tables")
            .max_height(if self.selected.is_some() {
                available * 0.32
            } else {
                available
            })
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if matches.is_empty() {
                    ui.colored_label(DIM, "Таблицы не найдены");
                }
                for i in matches {
                    let t = &self.model.tables[i];
                    let active = self.selected == Some(i);
                    let (r, resp) = ui.allocate_exact_size(vec2(258., 33.), Sense::click());
                    let tint = if active { MINT } else { DIM };
                    let p = ui.painter();
                    if active || resp.hovered() {
                        p.rect_filled(
                            r,
                            6.,
                            if active {
                                Color32::from_rgb(27, 68, 72)
                            } else {
                                CARD
                            },
                        );
                    }
                    if resp.has_focus() {
                        p.rect_stroke(r, 6., Stroke::new(1., MINT), StrokeKind::Inside);
                    }
                    table_icon(p, r.left_center() + vec2(15., 0.), 1., tint);
                    let label = t.label();
                    resp.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, active, &label)
                    });
                    p.with_clip_rect(ui.clip_rect().intersect(r.shrink2(vec2(32., 0.))))
                        .text(
                            r.left_center() + vec2(32., 0.),
                            Align2::LEFT_CENTER,
                            short(&label, 25),
                            FontId::proportional(14.),
                            if active { MINT } else { INK },
                        );
                    p.text(
                        r.right_center() - vec2(9., 0.),
                        Align2::RIGHT_CENTER,
                        t.columns.len().to_string(),
                        FontId::monospace(12.),
                        tint,
                    );
                    if resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(format!("{} · полей: {}", label, t.columns.len()))
                        .clicked()
                    {
                        self.selected = Some(i);
                        self.focus = Some(i);
                        if self.neighbors {
                            self.layout = true;
                            self.fit = true;
                        }
                    }
                }
            });
        if let Some(id) = self.selected {
            ui.separator();
            let t = &self.model.tables[id];
            let mut edit_notes = false;
            ui.horizontal(|ui| {
                ui.strong(short(&t.name, 20)).on_hover_text(t.label());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .small_button("Комментарии")
                        .on_hover_text(if self.studio.design {
                            "Изменить комментарии"
                        } else {
                            "Открыть локальную копию для комментариев"
                        })
                        .clicked()
                    {
                        edit_notes = true;
                    }
                });
            });
            let count = self
                .model
                .links
                .iter()
                .filter(|l| l.from == id || l.to == id)
                .count();
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.fields_tab, false, format!("Связи  {count}"));
                ui.selectable_value(
                    &mut self.fields_tab,
                    true,
                    format!("Поля  {}", t.columns.len()),
                );
            });
            let mut jump = None;
            ScrollArea::vertical()
                .id_salt(("detail", id, self.fields_tab))
                .show(ui, |ui| {
                    if !t.comment.is_empty() {
                        ui.label(&t.comment);
                        ui.separator();
                    }
                    if !self.fields_tab {
                        if count == 0 {
                            ui.weak("Внешних ключей нет");
                        }
                        for outgoing in [true, false] {
                            let mut first = true;
                            for l in &self.model.links {
                                if (if outgoing { l.from } else { l.to }) != id {
                                    continue;
                                }
                                let (dest, local, remote) = if outgoing {
                                    (l.to, l.col, l.target)
                                } else {
                                    (l.from, l.target, l.col)
                                };
                                let other = &self.model.tables[dest];
                                let color = if outgoing { MINT } else { BLUE };
                                if first {
                                    ui.label(
                                        RichText::new(if outgoing {
                                            "ССЫЛАЕТСЯ НА"
                                        } else {
                                            "ССЫЛКИ ИЗ"
                                        })
                                        .small()
                                        .strong()
                                        .color(color),
                                    );
                                    first = false;
                                }
                                let a = &t.columns[local].name;
                                let b = &other.columns[remote].name;
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 54.),
                                    Sense::click(),
                                );
                                let p = ui.painter_at(rect);
                                p.rect_filled(rect, 5., if resp.hovered() { EDGE } else { CARD });
                                p.rect_filled(
                                    Rect::from_min_size(rect.min, vec2(3., 54.)),
                                    2.,
                                    color,
                                );
                                p.text(
                                    rect.min + vec2(12., 15.),
                                    Align2::LEFT_CENTER,
                                    short(&other.label(), 31),
                                    FontId::proportional(14.),
                                    INK,
                                );
                                p.text(
                                    rect.min + vec2(12., 36.),
                                    Align2::LEFT_CENTER,
                                    short(a, 15),
                                    FontId::proportional(12.),
                                    DIM,
                                );
                                p.text(
                                    rect.right_top() + vec2(-11., 36.),
                                    Align2::RIGHT_CENTER,
                                    short(b, 15),
                                    FontId::proportional(12.),
                                    DIM,
                                );
                                let d = if outgoing { 1. } else { -1. };
                                p.arrow(
                                    pos2(rect.center().x - 10. * d, rect.top() + 36.),
                                    vec2(20. * d, 0.),
                                    Stroke::new(1.6_f32, color),
                                );
                                let tooltip = format!(
                                    "{}\n{}.{}\n{}.{}\nПерейти к таблице",
                                    l.name,
                                    t.label(),
                                    a,
                                    other.label(),
                                    b
                                );
                                if resp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text(tooltip)
                                    .clicked()
                                {
                                    jump = Some(dest);
                                }
                            }
                        }
                        return;
                    }
                    for c in &t.columns {
                        ui.horizontal_wrapped(|ui| {
                            if c.pk {
                                ui.colored_label(GOLD, "PK");
                            }
                            if c.fk {
                                ui.colored_label(BLUE, "FK");
                            }
                            ui.strong(&c.name);
                        });
                        ui.label(
                            RichText::new(format!(
                                "{}  {}",
                                c.ty,
                                if c.required { "NOT NULL" } else { "NULL" }
                            ))
                            .small()
                            .color(DIM),
                        );
                        if !c.comment.is_empty() {
                            ui.label(&c.comment);
                        }
                        ui.separator();
                    }
                });
            if let Some(dest) = jump {
                if !ids.contains(&dest) {
                    self.schema = None;
                    self.layout = true;
                }
                self.selected = Some(dest);
                self.focus = Some(dest);
                if self.neighbors {
                    self.layout = true;
                }
            }
            if edit_notes {
                self.open_comments(id);
            }
        }
    }
    fn arrange(&mut self, ids: &[usize]) {
        let full = ids.len() == self.model.tables.len();
        if full && self.model.positions.len() == ids.len() {
            self.positions = self
                .model
                .positions
                .iter()
                .copied()
                .map(Vec2::from)
                .collect();
            self.layout = false;
            return;
        }
        self.positions = vec![Vec2::ZERO; self.model.tables.len()];
        let count = ((ids.len() as f32).sqrt().ceil() as usize).max(1);
        let mut y = 0.;
        for row in ids.chunks(count) {
            let mut tallest = 0f32;
            for (x, &id) in row.iter().enumerate() {
                self.positions[id] = vec2(x as f32 * (W + 84.), y);
                tallest = tallest.max(height(&self.model.tables[id]));
            }
            y += tallest + 68.;
        }
        if full {
            self.model.positions = self.positions.iter().copied().map(Into::into).collect();
        }
        self.layout = false;
    }
    fn scale(&mut self, by: f32, point: Vec2) {
        if by == 1. {
            return;
        }
        self.auto_fit = false;
        let next = (self.zoom * by).clamp(0.015, 2.6);
        self.pan = point - (point - self.pan) * (next / self.zoom);
        self.zoom = next;
    }
    fn canvas(&mut self, ui: &mut Ui, by: f32) {
        let ids = self.visible();
        let area = ui.max_rect();
        let center = area.center() - area.min;
        if self.layout {
            self.arrange(&ids);
        }
        let p = ui.painter_at(area);
        p.rect_filled(area, 0., BG);
        if ids.is_empty() {
            p.text(
                area.center(),
                Align2::CENTER_CENTER,
                if self.studio.design {
                    "Откройте «Инструменты» и нажмите «+ Таблица»"
                } else {
                    "Нет доступных таблиц. Проверьте базу и права доступа."
                },
                FontId::proportional(17.),
                DIM,
            );
            return;
        }
        if self.auto_fit && self.canvas_size != area.size() {
            self.fit = true;
        }
        self.canvas_size = area.size();
        if self.fit {
            self.auto_fit = true;
            let mut bounds = Rect::NOTHING;
            for &i in &ids {
                bounds = bounds.union(Rect::from_min_size(
                    self.positions[i].to_pos2(),
                    vec2(W, height(&self.model.tables[i])),
                ));
            }
            self.zoom = ((area.width() - 72.) / bounds.width())
                .min((area.height() - 72.) / bounds.height())
                .clamp(0.015, 1.15);
            self.pan = center - bounds.center().to_vec2() * self.zoom;
            self.fit = false;
        }
        if let Some(i) = self.focus.take() {
            self.auto_fit = false;
            self.zoom = self.zoom.max(0.9);
            self.pan = center
                - (self.positions[i] + vec2(W, height(&self.model.tables[i]).min(400.)) * 0.5)
                    * self.zoom;
        }
        let bg = ui.interact(area, Id::new("pan"), Sense::click_and_drag());
        if bg.dragged() {
            self.auto_fit = false;
            self.pan += bg.drag_delta();
        }
        if bg.clicked() {
            self.selected = None;
            if self.neighbors {
                self.neighbors = false;
                self.layout = true;
                self.fit = true;
                return;
            }
        }
        self.scale(by, center);
        if ui.ui_contains_pointer() {
            let (delta, pos) = ui.input(|i| (i.raw_scroll_delta.y, i.pointer.hover_pos()));
            if let Some(pt) = pos {
                self.scale((delta * 0.002).exp(), pt - area.min);
            }
        }
        let z = self.zoom;
        let origin = area.min + self.pan;
        let gap = (32. * z).max(18.);
        let mut x = area.left() + self.pan.x.rem_euclid(gap);
        while x < area.right() {
            let mut y = area.top() + self.pan.y.rem_euclid(gap);
            while y < area.bottom() {
                p.circle_filled(pos2(x, y), 1., Color32::from_rgb(38, 48, 66));
                y += gap;
            }
            x += gap;
        }
        let mut boxes = vec![Rect::NOTHING; self.model.tables.len()];
        for &i in &ids {
            let mut rect = Rect::from_min_size(
                origin + self.positions[i] * z,
                vec2(W, height(&self.model.tables[i])) * z,
            );
            if area.intersects(rect) {
                let resp = ui
                    .interact(rect, Id::new(("table", i)), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::Grab);
                if resp.dragged() {
                    self.positions[i] += resp.drag_delta() / z;
                    if ids.len() == self.model.tables.len() {
                        self.model.positions[i] = self.positions[i].into();
                        self.studio.layout_changed();
                    }
                    rect = rect.translate(resp.drag_delta());
                }
                if resp.clicked() {
                    self.selected = Some(i);
                    if self.neighbors {
                        self.layout = true;
                        self.fit = true;
                    }
                }
                if resp.double_clicked() {
                    self.focus = Some(i);
                }
                if let Some(pos) = resp.hover_pos() {
                    let t = &self.model.tables[i];
                    let y = (pos.y - rect.top()) / z - H;
                    if y >= 0.
                        && let Some(c) = t.columns.get((y / ROW) as usize)
                    {
                        resp.on_hover_ui(|ui| {
                            ui.strong(format!("{} · {}", c.name, c.ty));
                            if !c.comment.is_empty() {
                                ui.label(&c.comment);
                            }
                        });
                    } else if z < 0.65 || !t.comment.is_empty() {
                        resp.on_hover_ui(|ui| {
                            ui.strong(t.label());
                            if !t.comment.is_empty() {
                                ui.label(&t.comment);
                            }
                        });
                    }
                }
            }
            boxes[i] = rect;
        }
        for l in &self.model.links {
            let (a, b) = (boxes[l.from], boxes[l.to]);
            if !a.is_positive() || !b.is_positive() {
                continue;
            }
            let active = self.selected == Some(l.from) || self.selected == Some(l.to);
            let color = if let Some(tint) = self.marks.get(&(l.from, Some(l.col))) {
                *tint
            } else if active {
                MINT
            } else if self.selected.is_some() {
                EDGE
            } else {
                Color32::from_rgb(95, 135, 188)
            };
            let same = (a.center().x - b.center().x).abs() < W * z;
            let right = a.center().x < b.center().x;
            let start = pos2(
                if same || right { a.right() } else { a.left() },
                a.top() + (H + (l.col as f32 + 0.5) * ROW) * z,
            );
            let end = pos2(
                if same || !right { b.right() } else { b.left() },
                b.top() + (H + (l.target as f32 + 0.5) * ROW) * z,
            );
            let bend = if same {
                a.right().max(b.right()) + 32. * z
            } else {
                (start.x + end.x) * 0.5
            };
            let stroke = Stroke::new(if active { 2.4_f32 } else { 1.4_f32 }, color);
            p.add(Shape::line(
                vec![start, pos2(bend, start.y), pos2(bend, end.y), end],
                stroke,
            ));
            p.circle_filled(start, 3.3 * z, color);
            let dx = (bend - end.x).signum() * 9. * z;
            p.add(Shape::convex_polygon(
                vec![end, end + vec2(dx, 5. * z), end + vec2(dx, -5. * z)],
                color,
                Stroke::NONE,
            ));
        }
        let query = self.query.trim().to_lowercase();
        for i in ids {
            let r = boxes[i];
            if !r.intersects(area) {
                continue;
            }
            let t = &self.model.tables[i];
            let selected = self.selected == Some(i);
            let hit = !query.is_empty()
                && (t.label().to_lowercase().contains(&query)
                    || t.comment.to_lowercase().contains(&query)
                    || t.columns.iter().any(|c| {
                        c.name.to_lowercase().contains(&query)
                            || c.comment.to_lowercase().contains(&query)
                    }));
            let border = if hit {
                GOLD
            } else {
                self.marks
                    .get(&(i, None))
                    .copied()
                    .unwrap_or(if selected { MINT } else { EDGE })
            };
            p.rect_filled(r.translate(vec2(0., 4.)), 8., Color32::from_black_alpha(58));
            p.rect_filled(r, 7., CARD);
            p.rect_filled(
                Rect::from_min_size(r.min, vec2(r.width(), H * z)),
                CornerRadius {
                    nw: 7,
                    ne: 7,
                    sw: 0,
                    se: 0,
                },
                if selected {
                    Color32::from_rgb(28, 76, 80)
                } else {
                    Color32::from_rgb(36, 51, 77)
                },
            );
            p.rect_stroke(
                r,
                7.,
                Stroke::new(if selected || hit { 2_f32 } else { 1_f32 }, border),
                StrokeKind::Inside,
            );
            if z < 0.16 {
                continue;
            }
            let text =
                |x: f32, y: f32, s: &str, size: f32, c: Color32, align: Align2, width: f32| {
                    let pt = r.min + vec2(x, y) * z;
                    let mut clip = r;
                    if align == Align2::LEFT_CENTER {
                        clip.max.x = pt.x + width * z
                    } else {
                        clip.min.x = pt.x - width * z
                    }
                    p.with_clip_rect(clip.intersect(area)).text(
                        pt,
                        align,
                        s,
                        FontId::proportional(size * z),
                        c,
                    );
                };
            table_icon(
                &p,
                r.min + vec2(20., 20.) * z,
                z,
                if selected { MINT } else { BLUE },
            );
            text(
                37.,
                20.,
                &short(&t.label(), 30),
                16.,
                self.marks.get(&(i, None)).copied().unwrap_or(INK),
                Align2::LEFT_CENTER,
                W - 47.,
            );
            if z < 0.32 {
                continue;
            }
            for (j, c) in t.columns.iter().enumerate() {
                let y = H + ROW * (j as f32 + 0.5);
                if r.top() + (y + ROW) * z < area.top() {
                    continue;
                }
                if r.top() + (y - ROW) * z > area.bottom() {
                    break;
                }
                if hit
                    && (c.name.to_lowercase().contains(&query)
                        || c.comment.to_lowercase().contains(&query))
                {
                    p.rect_filled(
                        Rect::from_min_size(
                            r.min + vec2(2., y - ROW / 2.) * z,
                            vec2(W - 4., ROW) * z,
                        ),
                        0.,
                        Color32::from_rgba_unmultiplied(249, 198, 99, 35),
                    );
                }
                if j > 0 {
                    p.line_segment(
                        [
                            r.min + vec2(9., y - ROW / 2.) * z,
                            r.min + vec2(W - 9., y - ROW / 2.) * z,
                        ],
                        Stroke::new(0.6, Color32::from_white_alpha(20)),
                    );
                }
                if c.pk || c.fk {
                    let badge = Rect::from_center_size(
                        r.min + vec2(if c.pk && c.fk { 24. } else { 18. }, y) * z,
                        vec2(if c.pk && c.fk { 42. } else { 27. }, 18.) * z,
                    );
                    p.rect_filled(
                        badge,
                        4.,
                        if c.pk {
                            Color32::from_rgb(69, 55, 39)
                        } else {
                            Color32::from_rgb(32, 56, 89)
                        },
                    );
                    text(
                        10.,
                        y,
                        if c.pk && c.fk {
                            "PK/FK"
                        } else if c.pk {
                            "PK"
                        } else {
                            "FK"
                        },
                        11.,
                        if c.pk { GOLD } else { BLUE },
                        Align2::LEFT_CENTER,
                        37.,
                    );
                }
                text(
                    48.,
                    y,
                    &short(&c.name, 17),
                    14.,
                    self.marks.get(&(i, Some(j))).copied().unwrap_or(INK),
                    Align2::LEFT_CENTER,
                    130.,
                );
                text(
                    W - 11.,
                    y,
                    &short(&c.ty, 14),
                    12.,
                    DIM,
                    Align2::RIGHT_CENTER,
                    91.,
                );
            }
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if self.services.open {
            self.services.show(ctx, &self.model);
            if self.studio.closing || ctx.input(|i| i.viewport().close_requested()) {
                self.studio_dialogs(ctx);
            }
            return;
        }
        if self.compare_screen(ctx) {
            if self.studio.closing || ctx.input(|i| i.viewport().close_requested()) {
                self.studio_dialogs(ctx);
            }
            return;
        }
        let mut by = 1.;
        if !self.dialog
            && !ctx.memory(|m| m.top_modal_layer().is_some())
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F))
        {
            self.collapsed = false;
            ctx.memory_mut(|m| m.request_focus(Id::new("table-search")));
        }
        TopBottomPanel::top("top")
            .exact_height(60.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(9.);
                    brand(ui);
                    ui.label(RichText::new("Schema Studio").size(21.).strong());
                    ui.colored_label(MINT, concat!("v", env!("CARGO_PKG_VERSION")));
                    ui.add_space(9.);
                    ui.separator();
                    ui.label(
                        RichText::new(short(
                            &self.title,
                            if ui.available_width() < 780. { 19 } else { 36 },
                        ))
                        .color(DIM),
                    )
                    .on_hover_text(&self.title);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(9.);
                        let label = if self.studio.dirty {
                            "Инструменты  *     "
                        } else {
                            "Инструменты      "
                        };
                        let response = ui
                            .add_sized([158., 35.], action(label))
                            .on_hover_text("Меню команд  ·  Ctrl+K");
                        let center = response.rect.right_center() - vec2(16., 0.);
                        let y = if self.tools_open { -2.5 } else { 2.5 };
                        ui.painter().add(Shape::line(
                            vec![
                                center + vec2(-5., -y),
                                center + vec2(0., y),
                                center + vec2(5., -y),
                            ],
                            Stroke::new(1.7, BG),
                        ));
                        if response.clicked()
                            || (!self.dialog
                                && !ctx.memory(|m| m.top_modal_layer().is_some())
                                && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)))
                        {
                            self.tools_open = !self.tools_open;
                        }
                        if ui
                            .add_enabled(
                                self.pending.is_none(),
                                Button::new(if self.services.dirty {
                                    "Карта сервисов *"
                                } else {
                                    "Карта сервисов"
                                }),
                            )
                            .on_hover_text("Объединить схемы нескольких микросервисов")
                            .clicked()
                        {
                            self.services.open = true;
                            self.tools_open = false;
                        }
                        if !self.studio.note.is_empty() {
                            ui.add(
                                Label::new(RichText::new(&self.studio.note).color(GOLD)).truncate(),
                            )
                            .on_hover_text(&self.studio.note);
                        }
                    });
                });
            });
        self.toolbar(ctx);
        TopBottomPanel::bottom("footer")
            .exact_height(44.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(8.);
                    if ui
                        .button(if self.collapsed {
                            "Показать таблицы"
                        } else {
                            "Скрыть таблицы"
                        })
                        .clicked()
                    {
                        self.collapsed = !self.collapsed;
                        self.fit = true;
                    }
                    ui.label(format!(
                        "Таблиц: {}   ·   Связей: {}",
                        self.model.tables.len(),
                        self.model.links.len()
                    ));
                    if ui.available_width() > 770. {
                        ui.colored_label(GOLD, "PK");
                        ui.label("Первичный ключ");
                        ui.colored_label(BLUE, "FK");
                        ui.label("Внешний ключ");
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.);
                        if ui.button("Расставить").clicked() {
                            if self.visible().len() == self.model.tables.len() {
                                self.model.positions.clear();
                                self.studio.layout_changed();
                            }
                            self.layout = true;
                            self.fit = true;
                        }
                        if ui.button("Вписать").clicked() {
                            self.fit = true;
                        }
                        if ui.button(" + ").on_hover_text("Увеличить").clicked() {
                            by = 1.2;
                        }
                        ui.label(format!("{:.0}%", self.zoom * 100.));
                        if ui.button(" − ").on_hover_text("Уменьшить").clicked() {
                            by = 1. / 1.2;
                        }
                    });
                });
            });
        if !self.collapsed {
            SidePanel::left("side")
                .resizable(false)
                .frame(Frame::new().fill(PANEL).inner_margin(14))
                .show(ctx, |ui| self.sidebar(ui));
        }
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| self.canvas(ui, by));
        self.connection(ctx);
        self.studio_dialogs(ctx);
    }
}

#[test]
fn neighborhood_and_layout() {
    let mut app = App {
        neighbors: true,
        selected: Some(1),
        ..Default::default()
    };
    assert_eq!(app.visible(), vec![0, 1, 2, 3]);
    app.arrange(&app.visible());
    assert!(app.positions[2].y > height(&app.model.tables[1]));
}
#[test]
#[ignore = "requires disposable PostgreSQL fixture"]
fn submit_form() {
    let mut app = App {
        dialog: true,
        login: Login {
            host: "127.0.0.1".into(),
            port: "56349".into(),
            tls: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let ctx = Context::default();
    let mut input = RawInput::default();
    input.events.push(Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let _ = ctx.run(input, |c| app.connection(c));
    for _ in 0..200 {
        if app.pending.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        let _ = ctx.run(Default::default(), |c| app.connection(c));
    }
    assert!(!app.dialog, "{}", app.error);
    assert_eq!(app.model.tables.len(), 3);
}

#[test]
fn sidebar_controls_stay_put_when_filtering() {
    let ctx = Context::default();
    let mut app = App {
        selected: Some(0),
        ..Default::default()
    };
    let frame = |app: &mut App| {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 740.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| app.sidebar(ui));
            },
        );
        let y = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == label => Some(t.pos.y),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing {label}"))
        };
        (y("Только связанные таблицы"), y("Комментарии"))
    };
    frame(&mut app);
    let initial = frame(&mut app);
    app.neighbors = true;
    assert_eq!(app.visible().len(), 2);
    assert_eq!(initial, frame(&mut app));
    app.query = "unknown".into();
    assert_eq!(initial, frame(&mut app));
}
