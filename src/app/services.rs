mod edges;
use super::*;
use crate::exchange;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const COLORS: [Color32; 6] = [
    MINT,
    BLUE,
    GOLD,
    Color32::from_rgb(193, 154, 255),
    Color32::from_rgb(255, 148, 154),
    Color32::from_rgb(110, 214, 249),
];
#[derive(Serialize, Deserialize)]
struct Service {
    id: u64,
    name: String,
    description: String,
    color: usize,
    pos: [f32; 2],
    collapsed: bool,
    schema: Model,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
struct Field {
    service: u64,
    schema: String,
    table: String,
    column: String,
}
impl Field {
    fn new(id: u64, t: &Table, c: usize) -> Self {
        Self {
            service: id,
            schema: t.schema.clone(),
            table: t.name.clone(),
            column: t.columns[c].name.clone(),
        }
    }
    fn label(&self) -> String {
        format!("{}.{}.{}", self.schema, self.table, self.column)
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
struct Relation {
    from: Field,
    to: Field,
}
#[derive(Serialize, Deserialize)]
struct Project {
    version: u32,
    name: String,
    services: Vec<Service>,
    links: Vec<Relation>,
}
impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            name: "Новая карта".into(),
            services: vec![],
            links: vec![],
        }
    }
}
impl Project {
    fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("Неизвестная версия карты".into());
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for s in &self.services {
            if !ids.insert(s.id)
                || s.id > u32::MAX as u64
                || s.name.trim().is_empty()
                || !names.insert(s.name.trim().to_lowercase())
                || s.color >= COLORS.len()
                || !s.pos.iter().all(|x| x.is_finite() && x.abs() < 1e7)
            {
                return Err("Проверьте имена, цвета и координаты сервисов".into());
            }
            exchange::validate(&s.schema)?;
        }
        let mut pairs = HashSet::new();
        for r in &self.links {
            if r.from.service == r.to.service
                || !ids.contains(&r.from.service)
                || !ids.contains(&r.to.service)
                || !pairs.insert((&r.from, &r.to))
                || pairs.contains(&(&r.to, &r.from))
            {
                return Err("Некорректная межсервисная связь".into());
            }
        }
        Ok(())
    }
    fn add(&mut self, mut name: String, schema: Model) {
        let n = self.services.len();
        let used: HashSet<_> = self.services.iter().map(|s| s.id).collect();
        let id = (1..).find(|i| !used.contains(i)).unwrap();
        if name.trim().is_empty() {
            name = format!("Сервис {id}")
        }
        while self
            .services
            .iter()
            .any(|s| s.name.trim().to_lowercase() == name.trim().to_lowercase())
        {
            name.push_str(" +")
        }
        let x = self
            .services
            .iter()
            .map(|s| s.pos[0] + s.size().x + 100.)
            .fold(0., f32::max);
        self.services.push(Service {
            id,
            name,
            description: String::new(),
            color: n % COLORS.len(),
            pos: [x, 0.],
            collapsed: false,
            schema,
        });
    }
    fn connect(&mut self, from: Field, to: Field) -> bool {
        if from.service == to.service
            || self
                .links
                .iter()
                .any(|l| (l.from == from && l.to == to) || (l.from == to && l.to == from))
        {
            return false;
        }
        self.links.push(Relation { from, to });
        true
    }
    fn suggestions(&self) -> Vec<Relation> {
        let mut keys: HashMap<String, Vec<Field>> = HashMap::new();
        for s in &self.services {
            for t in &s.schema.tables {
                for (i, c) in t.columns.iter().enumerate() {
                    if c.pk && c.name.eq_ignore_ascii_case("id") {
                        let name = t.name.to_lowercase();
                        let stem = name
                            .strip_suffix("ies")
                            .map(|v| format!("{v}y"))
                            .unwrap_or_else(|| name.strip_suffix('s').unwrap_or(&name).to_owned());
                        keys.entry(format!("{stem}_id"))
                            .or_default()
                            .push(Field::new(s.id, t, i));
                    }
                }
            }
        }
        let mut result = vec![];
        for s in &self.services {
            for t in &s.schema.tables {
                for (i, c) in t.columns.iter().enumerate() {
                    if !c.fk
                        && let Some(targets) = keys.get(&c.name.to_lowercase())
                    {
                        let from = Field::new(s.id, t, i);
                        for to in targets {
                            if s.id != to.service
                                && !self.links.iter().any(|r| {
                                    r.from == from && r.to == *to || r.to == from && r.from == *to
                                })
                            {
                                result.push(Relation {
                                    from: from.clone(),
                                    to: to.clone(),
                                });
                                if result.len() == 100 {
                                    return result;
                                }
                            }
                        }
                    }
                }
            }
        }
        result
    }
    fn example() -> Self {
        let m = db::demo();
        let mut p = Self {
            name: "Интернет-магазин".into(),
            ..Self::default()
        };
        for (name, ids) in [
            ("Клиенты", &[0usize][..]),
            ("Заказы", &[1, 2]),
            ("Каталог", &[4, 5]),
            ("Платежи", &[3]),
        ] {
            let mut model = Model::default();
            for &i in ids {
                let mut t = m.tables[i].clone();
                for c in &mut t.columns {
                    c.fk = false
                }
                model.tables.push(t)
            }
            for l in &m.links {
                if let (Some(from), Some(to)) = (
                    ids.iter().position(|i| *i == l.from),
                    ids.iter().position(|i| *i == l.to),
                ) {
                    model.tables[from].columns[l.col].fk = true;
                    model.links.push(db::Link {
                        from,
                        to,
                        ..l.clone()
                    });
                }
            }
            p.add(name.into(), model);
        }
        p.services[1].pos[1] = 46.;
        p.services[3].pos = [0., 330.];
        p.links = p.suggestions();
        p
    }
}
#[derive(Default)]
pub(super) struct Workspace {
    pub(super) open: bool,
    pub(super) dirty: bool,
    project: Project,
    pan: Vec2,
    zoom: f32,
    fit: bool,
    message: String,
    drag: Option<Field>,
    suggestions: Option<Vec<Relation>>,
    editor: Option<edges::Editor>,
    picker: Option<Picker>,
    confirm: Option<Command>,
    selected: Option<u64>,
}
enum Command {
    Replace(Project),
    Remove(u64),
    Refresh(u64, Model),
}
impl Workspace {
    fn apply(&mut self, cmd: Command) {
        self.suggestions = None;
        self.drag = None;
        self.message.clear();
        self.fit = true;
        self.dirty = true;
        match cmd {
            Command::Replace(p) => {
                self.project = p;
                self.dirty = false;
                self.selected = None;
            }
            Command::Remove(id) => {
                self.project.services.retain(|s| s.id != id);
                self.project
                    .links
                    .retain(|l| l.from.service != id && l.to.service != id);
                self.selected = None;
            }
            Command::Refresh(id, m) => {
                if let Some(s) = self.project.services.iter_mut().find(|s| s.id == id) {
                    s.schema = m
                }
            }
        }
    }
    fn replace(&mut self, p: Project) {
        if self.dirty {
            self.confirm = Some(Command::Replace(p))
        } else {
            self.apply(Command::Replace(p))
        }
    }
    fn file(&mut self, save: bool) -> Result<(), String> {
        if save {
            self.project.validate()?
        }
        let Some(path) = exchange::choose_map(save)? else {
            return Ok(());
        };
        if save {
            exchange::save_json(&path, &self.project)?;
            self.dirty = false;
            self.message = "Карта сохранена".into();
        } else {
            let p: Project = serde_json::from_slice(&exchange::read_bytes(&path)?)
                .map_err(|_| "Не удалось прочитать карту .ssmap")?;
            p.validate()?;
            self.replace(p);
        }
        Ok(())
    }
    fn pick(&mut self, current: &Model, id: Option<u64>) {
        let projects = match crate::store::Library::load() {
            Ok(lib) => lib.projects,
            Err(e) => {
                self.message = e;
                Default::default()
            }
        };
        let mut sources = vec![("Текущая схема".into(), current.clone())];
        sources.extend(projects);
        let mut picker = Picker {
            sources,
            id,
            ..Default::default()
        };
        picker.select(0);
        self.picker = Some(picker);
    }
    fn add_selection(&mut self, picker: Picker) {
        let (_, model) = &picker.sources[picker.index];
        if let Some(id) = picker.id {
            self.confirm = Some(Command::Refresh(id, subset(model, &picker.names)));
            return;
        }
        if picker.separate && picker.names.len() > 1 {
            let mut service_ids = HashMap::new();
            for name in picker.names {
                self.project
                    .add(name.clone(), subset(model, &BTreeSet::from([name.clone()])));
                service_ids.insert(name, self.project.services.last().unwrap().id);
            }
            for link in &model.links {
                let (a, b) = (&model.tables[link.from], &model.tables[link.to]);
                if a.schema != b.schema
                    && let (Some(&from), Some(&to)) =
                        (service_ids.get(&a.schema), service_ids.get(&b.schema))
                {
                    self.project.connect(
                        Field::new(from, a, link.col),
                        Field::new(to, b, link.target),
                    );
                }
            }
        } else {
            self.project.add(picker.name, subset(model, &picker.names));
        }
        self.selected = self.project.services.last().map(|s| s.id);
        self.fit = true;
        self.dirty = true;
        self.suggestions = None;
    }
    fn show_result(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.message = e
        }
    }
    pub(super) fn show(&mut self, ctx: &Context, current: &Model) {
        TopBottomPanel::top("services-header")
            .exact_height(60.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if ui.button("К схеме").clicked() {
                        self.open = false
                    }
                    ui.separator();
                    brand(ui);
                    ui.heading("Карта сервисов");
                    ui.colored_label(MINT, concat!("v", env!("CARGO_PKG_VERSION")));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(action(if self.dirty {
                                "Сохранить *"
                            } else {
                                "Сохранить"
                            }))
                            .clicked()
                        {
                            let r = self.file(true);
                            self.show_result(r)
                        }
                        if ui.button("Открыть").clicked() {
                            let r = self.file(false);
                            self.show_result(r)
                        }
                        if ui.button("Новая").clicked() {
                            self.replace(Project::default())
                        }
                        if ui.button("Пример").clicked() {
                            self.replace(Project::example())
                        }
                    });
                });
            });
        TopBottomPanel::bottom("service-footer")
            .exact_height(42.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.colored_label(MINT, format!("Сервисов  {}", self.project.services.len()));
                    ui.separator();
                    ui.colored_label(
                        GOLD,
                        format!("Связей между сервисами  {}", self.project.links.len()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Вписать").clicked() {
                            self.fit = true
                        }
                        ui.label(format!("{:.0}%", self.zoom * 100.));
                        if ui.button("Развернуть все").clicked() {
                            self.fold(false)
                        }
                        if ui.button("Свернуть все").clicked() {
                            self.fold(true)
                        }
                    });
                });
            });
        SidePanel::left("service-list")
            .exact_width(292.)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(14))
            .show(ctx, |ui| self.sidebar(ui, current));
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| self.canvas(ui));
        if self.editor.is_some() {
            self.edit_relation(ctx);
            return;
        }
        if let Some(mut picker) = self.picker.take() {
            match picker.show(ctx) {
                Some(true) => self.add_selection(picker),
                Some(false) => {}
                None => self.picker = Some(picker),
            }
            return;
        }
        if let Some(cmd) = self.confirm.take() {
            let mut accept = false;
            let mut cancel = false;
            Modal::new(Id::new("map-confirm")).show(ctx, |ui| {
                ui.set_width(380.);
                ui.heading(match &cmd {
                    Command::Replace(_) => "Закрыть карту без сохранения?".into(),
                    Command::Remove(_) => "Удалить сервис и его связи с карты?".into(),
                    Command::Refresh(_, m) => format!(
                        "Заменить схему сервиса? Таблиц в новой схеме: {}",
                        m.tables.len()
                    ),
                });
                if matches!(cmd, Command::Refresh(..)) {
                    ui.label("Связи с отсутствующими полями сохранятся с пометкой «Проверить».");
                }
                ui.horizontal(|ui| {
                    cancel =
                        ui.button("Отмена").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                    accept = ui.button("Подтвердить").clicked();
                });
            });
            if accept {
                self.apply(cmd)
            } else if !cancel {
                self.confirm = Some(cmd)
            }
        }
    }
    fn fold(&mut self, value: bool) {
        for s in &mut self.project.services {
            s.collapsed = value
        }
        self.dirty = true;
        self.fit = true
    }
    fn sidebar(&mut self, ui: &mut Ui, current: &Model) {
        ui.set_width(264.);
        self.dirty |= ui
            .add(
                TextEdit::singleline(&mut self.project.name)
                    .font(TextStyle::Heading)
                    .desired_width(260.),
            )
            .changed();
        if ui
            .add_sized([264., 32.], action("+ Добавить сервис"))
            .on_hover_text("Из редактора, сохранённого проекта или файла")
            .clicked()
        {
            self.pick(current, None)
        }
        ui.label(
            RichText::new(
                "Перетащите поле на поле другого сервиса. Нажмите на стрелку, чтобы изменить связь.",
            )
            .small()
            .color(DIM),
        );
        if self.dirty && self.message == "Карта сохранена" {
            self.message.clear();
        }
        if !self.message.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("×").clicked() {
                    self.message.clear()
                }
                ui.colored_label(GOLD, &self.message);
            });
        }
        ui.separator();
        ScrollArea::vertical().id_salt("map-scroll").show(ui, |ui| {
            let mut refresh = None;
            for s in &mut self.project.services {
                ui.push_id(s.id, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(if s.collapsed { "+" } else { "−" }).clicked() {
                            s.collapsed = !s.collapsed;
                            self.fit = true;
                            self.dirty = true
                        }
                        if ui
                            .selectable_label(
                                self.selected == Some(s.id),
                                RichText::new(short(&s.name, 20))
                                    .color(COLORS[s.color])
                                    .strong(),
                            )
                            .on_hover_text(&s.name)
                            .clicked()
                        {
                            self.selected = if self.selected == Some(s.id) {
                                None
                            } else {
                                Some(s.id)
                            }
                        }
                        ui.label(
                            RichText::new(s.schema.tables.len().to_string())
                                .small()
                                .color(DIM),
                        );
                    });
                    if self.selected == Some(s.id) {
                        self.dirty |= ui.text_edit_singleline(&mut s.name).changed();
                        self.dirty |= ui
                            .add(
                                TextEdit::multiline(&mut s.description)
                                    .hint_text("Описание сервиса")
                                    .desired_rows(2),
                            )
                            .changed();
                        ui.horizontal(|ui| {
                            for (i, col) in COLORS.iter().enumerate() {
                                let swatch = ui.add_sized([25., 22.], Button::new("").fill(*col));
                                if i == s.color {
                                    let c = swatch.rect.center();
                                    ui.painter().add(Shape::line(
                                        vec![
                                            c + vec2(-5., 0.),
                                            c + vec2(-1., 4.),
                                            c + vec2(6., -4.),
                                        ],
                                        Stroke::new(2., BG),
                                    ));
                                }
                                if swatch.clicked() {
                                    s.color = i;
                                    self.dirty = true
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Обновить").clicked() {
                                refresh = Some(s.id)
                            }
                            if ui.button("Удалить").clicked() {
                                self.confirm = Some(Command::Remove(s.id))
                            }
                        });
                        ui.separator();
                    }
                });
            }
            if let Some(id) = refresh {
                self.pick(current, Some(id))
            }
            ui.separator();
            if ui.button("Найти возможные связи").clicked() {
                self.suggestions = Some(self.project.suggestions())
            }
            if let Some(items) = &mut self.suggestions {
                let mut hide = false;
                ui.horizontal(|ui| {
                    ui.colored_label(BLUE, format!("Предложения: {}", items.len()));
                    hide = ui.small_button("×").clicked();
                });
                let mut take = None;
                for (i, r) in items.iter().enumerate() {
                    if relation_ui(ui, &self.project.services, r, "Добавить") {
                        take = Some(i)
                    }
                }
                if let Some(i) = take {
                    let r = items.remove(i);
                    self.dirty |= self.project.connect(r.from, r.to);
                }
                if hide {
                    self.suggestions = None
                }
            }
            ui.add_space(6.);
            ui.label(RichText::new("МЕЖСЕРВИСНЫЕ СВЯЗИ").small().color(DIM));
            for (i, r) in self.project.links.iter().enumerate() {
                if relation_ui(ui, &self.project.services, r, "Изменить") {
                    self.editor = Some(edges::Editor::logical(i, r.clone()));
                }
            }
        });
    }
    fn canvas(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let bg = ui.allocate_rect(rect, Sense::click_and_drag());
        let p = ui.painter();
        if self.project.services.is_empty() {
            let c = rect.center();
            p.text(
                c - vec2(0., 62.),
                Align2::CENTER_CENTER,
                "Карта микросервисов",
                FontId::proportional(26.),
                INK,
            );
            p.text(
                c - vec2(0., 20.),
                Align2::CENTER_CENTER,
                "Добавьте схему из редактора, проекта или файла",
                FontId::proportional(15.),
                DIM,
            );
            if ui
                .put(
                    Rect::from_center_size(c + vec2(0., 32.), vec2(200., 38.)),
                    action("Посмотреть пример"),
                )
                .clicked()
            {
                self.replace(Project::example())
            }
            return;
        }
        let mut bounds = Rect::NOTHING;
        for s in &self.project.services {
            bounds = bounds.union(Rect::from_min_size(s.pos.into(), s.size()))
        }
        if self.fit || self.zoom == 0. {
            self.zoom = ((rect.width() - 64.) / bounds.width())
                .min((rect.height() - 64.) / bounds.height())
                .clamp(0.08, 1.25);
            self.pan = -bounds.center().to_vec2() * self.zoom;
            self.fit = false;
        }
        if bg.dragged() && self.drag.is_none() {
            self.pan += bg.drag_delta()
        }
        if let Some(pos) = ui.ctx().pointer_hover_pos().filter(|p| rect.contains(*p))
            && ui.ui_contains_pointer()
        {
            let old = self.zoom;
            self.zoom =
                (old * (ui.input(|i| i.smooth_scroll_delta.y) * 0.002).exp()).clamp(0.08, 2.5);
            let v = pos - rect.center();
            self.pan = v - (v - self.pan) * (self.zoom / old);
        }
        let z = self.zoom;
        let origin = rect.center() + self.pan;
        let p = ui.painter().clone();
        let mut endpoints = HashMap::new();
        let mut folded = HashMap::new();
        let mut target = None;
        let mut paths = edges::Paths::default();
        let mut header_click = None;
        let mut start = None;
        for s in &mut self.project.services {
            let color = COLORS[s.color];
            let box_rect = Rect::from_min_size(origin + Vec2::from(s.pos) * z, s.size() * z);
            let top = Rect::from_min_size(box_rect.min, vec2(box_rect.width(), 60. * z));
            let header = ui
                .interact(top, Id::new(("service", s.id)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text(format!("{}\n{}", s.name, s.description));
            if header.dragged() {
                let pos = Vec2::from(s.pos) + header.drag_delta() / z;
                s.pos = pos.into();
                self.dirty = true
            }
            if header.clicked() {
                let toggle = header.double_clicked()
                    || header
                        .interact_pointer_pos()
                        .is_some_and(|pos| pos.x > top.right() - 36. * z);
                header_click = Some((s.id, toggle));
            }
            p.rect_filled(box_rect, 10., PANEL);
            p.rect_filled(top, 9., color.gamma_multiply(0.14));
            p.rect_stroke(
                box_rect,
                10.,
                Stroke::new(if self.selected == Some(s.id) { 2. } else { 1. }, color),
                StrokeKind::Inside,
            );
            let text = |pos: Pos2, align: Align2, label: String, size: f32, col: Color32| {
                p.text(pos, align, label, FontId::proportional(size * z), col);
            };
            text(
                top.min + vec2(16., 8.) * z,
                Align2::LEFT_TOP,
                short(&s.name, 25),
                19.,
                color,
            );
            text(
                top.min + vec2(16., 34.) * z,
                Align2::LEFT_TOP,
                format!(
                    "{}   ·   Таблиц: {}",
                    short(&s.schema.dialect, 18),
                    s.schema.tables.len()
                ),
                13.,
                DIM,
            );
            text(
                top.right_center() - vec2(18. * z, 0.),
                Align2::CENTER_CENTER,
                if s.collapsed { "+" } else { "−" }.into(),
                20.,
                color,
            );
            if s.collapsed {
                folded.insert(s.id, top);
                continue;
            }
            let mut offset = vec2(16., 76.);
            let mut rows = HashMap::new();
            for (i, t) in s.schema.tables.iter().enumerate() {
                if i > 0 && i % s.chunk() == 0 {
                    offset.x += W + 48.;
                    offset.y = 76.;
                }
                let card = Rect::from_min_size(box_rect.min + offset * z, vec2(W, height(t)) * z);
                offset.y += height(t) + 18.;
                p.rect_filled(card, 6., CARD);
                let title = Rect::from_min_size(card.min, vec2(W, H) * z);
                p.rect_filled(title, 5., EDGE);
                table_icon(&p, title.left_center() + vec2(18. * z, 0.), z, color);
                text(
                    title.left_center() + vec2(36. * z, 0.),
                    Align2::LEFT_CENTER,
                    short(&t.label(), 27),
                    15.,
                    INK,
                );
                for (j, c) in t.columns.iter().enumerate() {
                    let row = Rect::from_min_size(
                        title.left_bottom() + vec2(0., j as f32 * ROW * z),
                        vec2(W, ROW) * z,
                    );
                    let field = Field::new(s.id, t, j);
                    let resp = ui
                        .interact(row, Id::new(("field", s.id, i, j)), Sense::drag())
                        .on_hover_cursor(CursorIcon::Crosshair)
                        .on_hover_text(format!("{} · {}\n{}", field.label(), c.ty, c.comment));
                    if resp.drag_started() {
                        self.drag = Some(field.clone())
                    }
                    if resp.hovered() || self.drag.is_some() && resp.contains_pointer() {
                        p.rect_filled(row, 3., EDGE);
                        target = Some(field.clone())
                    }
                    if self.drag.as_ref() == Some(&field) {
                        start = Some(row)
                    }
                    let left = row.left_center();
                    if c.pk || c.fk {
                        text(
                            left + vec2(6. * z, 0.),
                            Align2::LEFT_CENTER,
                            if c.pk { "PK" } else { "FK" }.into(),
                            11.,
                            if c.pk { GOLD } else { BLUE },
                        );
                    }
                    text(
                        left + vec2(32. * z, 0.),
                        Align2::LEFT_CENTER,
                        short(&c.name, 19),
                        14.,
                        INK,
                    );
                    text(
                        row.right_center() - vec2(8. * z, 0.),
                        Align2::RIGHT_CENTER,
                        short(&c.ty, 11),
                        12.,
                        DIM,
                    );
                    rows.insert((i, j), row);
                    endpoints.insert(field, row);
                }
            }
            for (i, l) in s.schema.links.iter().enumerate() {
                if let (Some(a), Some(b)) =
                    (rows.get(&(l.from, l.col)), rows.get(&(l.to, l.target)))
                {
                    paths.add(Some(s.id), i, *a, *b, z)
                }
            }
        }

        let anchor = |f: &Field, source: bool| {
            if let Some(top) = folded.get(&f.service) {
                self.project
                    .services
                    .iter()
                    .find(|s| s.id == f.service && s.contains(f))
                    .map(|_| top.translate(vec2(0., if source { -7. * z } else { 7. * z })))
            } else {
                endpoints.get(f).copied()
            }
        };
        for (i, r) in self.project.links.iter().enumerate() {
            if let (Some(a), Some(b)) = (anchor(&r.from, true), anchor(&r.to, false)) {
                paths.add(None, i, a, b, z)
            }
        }
        paths.draw(ui, self);
        if self.editor.is_none()
            && let Some((id, toggle)) = header_click
        {
            self.selected = Some(id);
            if toggle && let Some(s) = self.project.services.iter_mut().find(|s| s.id == id) {
                s.collapsed = !s.collapsed;
                self.dirty = true;
                self.fit = true;
            }
        }
        if let (Some(a), Some(pos)) = (start, ui.input(|i| i.pointer.interact_pos())) {
            p.line_segment([a.center(), pos], Stroke::new(2., GOLD));
        }
        if ui.input(|i| i.pointer.any_released())
            && let Some(from) = self.drag.take()
            && let Some(to) = target
        {
            if self.project.connect(from, to) {
                self.dirty = true;
                self.message.clear();
                self.suggestions = None
            } else {
                self.message =
                    "Выберите поле другого сервиса и проверьте, нет ли уже такой связи.".into()
            }
        }
    }
}
impl Service {
    fn chunk(&self) -> usize {
        (self.schema.tables.len() as f32).sqrt().ceil().max(1.) as usize
    }
    fn size(&self) -> Vec2 {
        if self.collapsed {
            return vec2(W + 32., 60.);
        }
        let mut size = vec2(W + 32., 96.);
        for (i, chunk) in self.schema.tables.chunks(self.chunk()).enumerate() {
            size.x = W + 32. + i as f32 * (W + 48.);
            size.y = size
                .y
                .max(76. + chunk.iter().map(|t| height(t) + 18.).sum::<f32>());
        }
        size
    }
    fn contains(&self, f: &Field) -> bool {
        self.schema.tables.iter().any(|t| {
            t.schema == f.schema
                && t.name == f.table
                && t.columns.iter().any(|c| c.name == f.column)
        })
    }
}
fn relation_ui(ui: &mut Ui, services: &[Service], r: &Relation, label: &str) -> bool {
    let mut clicked = false;
    Frame::new()
        .fill(CARD)
        .inner_margin(8)
        .corner_radius(6)
        .show(ui, |ui| {
            ui.set_width(244.);
            for (f, prefix) in [(&r.from, "Из · "), (&r.to, "Куда · ")] {
                if let Some(s) = services.iter().find(|s| s.id == f.service) {
                    ui.colored_label(COLORS[s.color], format!("{prefix}{}", s.name));
                    ui.label(RichText::new(f.label()).small());
                    if !s.contains(f) {
                        ui.colored_label(GOLD, "Проверить · поле отсутствует");
                    }
                }
            }
            clicked = ui.small_button(label).clicked();
        });
    clicked
}
fn subset(model: &Model, names: &BTreeSet<String>) -> Model {
    let mut result = Model {
        dialect: model.dialect.clone(),
        ..Default::default()
    };
    let mut ids = HashMap::new();
    for (i, t) in model.tables.iter().enumerate() {
        if names.contains(&t.schema) {
            ids.insert(i, result.tables.len());
            result.tables.push(t.clone());
            if let Some(pos) = model.positions.get(i) {
                result.positions.push(*pos)
            }
        }
    }
    for link in &model.links {
        if let Some(&from) = ids.get(&link.from) {
            result.tables[from].columns[link.col].fk = false;
            if let Some(&to) = ids.get(&link.to) {
                result.links.push(db::Link {
                    from,
                    to,
                    ..link.clone()
                });
            }
        }
    }
    for l in &result.links {
        result.tables[l.from].columns[l.col].fk = true
    }
    result
}
#[derive(Default)]
struct Picker {
    id: Option<u64>,
    sources: Vec<(String, Model)>,
    index: usize,
    names: BTreeSet<String>,
    name: String,
    separate: bool,
    error: String,
}
impl Picker {
    fn select(&mut self, index: usize) {
        self.index = index;
        let (name, m) = &self.sources[index];
        self.name = if index == 0 {
            "Сервис".into()
        } else {
            name.clone()
        };
        self.names = m.tables.iter().map(|t| t.schema.clone()).collect();
        self.error = exchange::validate(m).err().unwrap_or_default();
        self.separate = false;
    }
    fn file(&mut self) -> Result<(), String> {
        let Some(path) = exchange::choose(false)? else {
            return Ok(());
        };
        let (mut name, m, skipped) = exchange::load(&path)?;
        if skipped > 0 {
            return Err(format!(
                "Пропущено команд SQL: {skipped}. Проверьте схему в редакторе."
            ));
        }
        if name.is_empty() {
            name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        }
        self.sources.push((name, m));
        self.select(self.sources.len() - 1);
        Ok(())
    }
    fn show(&mut self, ctx: &Context) -> Option<bool> {
        let mut decision = None;
        Modal::new(Id::new("service-source")).show(ctx, |ui| {
            ui.set_width(620.);
            ui.horizontal(|ui| {
                ui.heading(if self.id.is_some() {
                    "Обновить сервис"
                } else {
                    "Добавить сервис"
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("×").clicked() {
                        decision = Some(false)
                    }
                });
            });
            ui.separator();
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                ui.colored_label(DIM, "ИСТОЧНИК");
                if ui.button("Открыть .pgmap или SQL…").clicked()
                    && let Err(e) = self.file()
                {
                    self.error = e;
                }
                let mut select = None;
                ScrollArea::vertical()
                    .id_salt("saved-models")
                    .max_height(196.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, (name, m)) in self.sources.iter().enumerate() {
                            ui.push_id(i, |ui| {
                                if i == 1 {
                                    ui.label(
                                        RichText::new("Сохранённые проекты и файлы")
                                            .small()
                                            .color(DIM),
                                    );
                                }
                                if ui
                                    .selectable_label(i == self.index, short(name, 30))
                                    .on_hover_text(name)
                                    .clicked()
                                {
                                    select = Some(i)
                                }
                                ui.label(
                                    RichText::new(format!(
                                        "{}   ·   Таблиц: {}",
                                        m.dialect,
                                        m.tables.len()
                                    ))
                                    .small()
                                    .color(DIM),
                                );
                            });
                        }
                        if self.sources.len() == 1 {
                            ui.label(
                                "Сохраните схему в разделе «Проекты», чтобы увидеть её здесь.",
                            );
                        }
                    });
                if let Some(i) = select {
                    self.select(i)
                }
                let ui = &mut cols[1];
                let mut counts = std::collections::BTreeMap::new();
                for t in &self.sources[self.index].1.tables {
                    *counts.entry(t.schema.clone()).or_insert(0usize) += 1;
                }
                ui.horizontal(|ui| {
                    ui.colored_label(DIM, "СХЕМЫ БАЗЫ");
                    if ui.small_button("Все").clicked() {
                        self.names = counts.keys().cloned().collect()
                    }
                    if ui.small_button("Снять").clicked() {
                        self.names.clear()
                    }
                });
                let many = counts.len() > 1;
                ScrollArea::vertical()
                    .id_salt("namespaces")
                    .max_height(130.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if counts.is_empty() {
                            ui.label("В источнике нет таблиц.");
                        }
                        for (name, n) in counts {
                            let mut enabled = self.names.contains(&name);
                            if ui
                                .checkbox(&mut enabled, format!("{}   ·   {}", short(&name, 24), n))
                                .on_hover_text(&name)
                                .changed()
                            {
                                if enabled {
                                    self.names.insert(name);
                                } else {
                                    self.names.remove(&name);
                                }
                            }
                        }
                    });
                if self.id.is_none() {
                    if many {
                        ui.checkbox(&mut self.separate, "Отдельный сервис для каждой схемы");
                    }
                    if !self.separate || self.names.len() < 2 {
                        ui.label("Название сервиса");
                        ui.text_edit_singleline(&mut self.name);
                    }
                }
            });
            if !self.error.is_empty() {
                ui.colored_label(GOLD, &self.error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let total = self.sources[self.index]
                    .1
                    .tables
                    .iter()
                    .filter(|t| self.names.contains(&t.schema))
                    .count();
                ui.label(format!(
                    "Выбрано схем: {}   ·   Таблиц: {total}",
                    self.names.len()
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            total > 0 && self.error.is_empty(),
                            action(if self.id.is_some() {
                                "Продолжить"
                            } else {
                                "Добавить на карту"
                            }),
                        )
                        .clicked()
                    {
                        decision = Some(true)
                    }
                    if ui.button("Отмена").clicked() || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        decision = Some(false)
                    }
                });
            });
        });
        decision
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_namespaces() {
        let mut m = db::demo();
        m.tables[0].schema = "clients".into();
        m.tables[3].schema = "billing".into();
        let mut picker = Picker {
            sources: vec![("Demo".into(), m)],
            ..Default::default()
        };
        picker.select(0);
        picker.separate = true;
        picker.names.remove("billing");
        let mut w = Workspace::default();
        w.add_selection(picker);
        w.project.validate().unwrap();
        assert_eq!(w.project.services.len(), 2);
        assert_eq!(w.project.links.len(), 1);
        assert_eq!(w.project.links[0].to.schema, "clients");
        let shop = &w.project.services[1].schema;
        assert_eq!(shop.tables.len(), 4);
        assert_eq!(shop.links.len(), 3);
        assert!(!shop.tables[0].columns[1].fk);
        assert_eq!(shop.tables[shop.links[0].to].name, "orders");
    }
    #[test]
    fn map_round_trip() {
        let mut p = Project::example();
        p.services[2].collapsed = true;
        p.services[2].schema.dialect = "mysql".into();
        p.services[2].description = "Каталог товаров".into();
        p.validate().unwrap();
        let path =
            std::env::temp_dir().join(format!("studio-{}-map-test.ssmap", std::process::id()));
        exchange::save_json(&path, &p).unwrap();
        let bytes = exchange::read_bytes(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let loaded: Project = serde_json::from_slice(&bytes).unwrap();
        loaded.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            serde_json::to_value(&loaded).unwrap()
        );
        assert_eq!(loaded.links.len(), 3);
        assert_eq!(loaded.services.len(), 4);
    }
    #[test]
    fn logical_links_are_separate_from_sql() {
        let mut p = Project::example();
        p.links.clear();
        let sql = |p: &Project| {
            p.services
                .iter()
                .map(|s| crate::generate::sql(&s.schema).unwrap())
                .collect::<Vec<_>>()
        };
        let before = sql(&p);
        let suggestions = p.suggestions();
        assert_eq!(suggestions.len(), 3);
        for r in suggestions {
            assert!(p.connect(r.from.clone(), r.to.clone()));
            assert!(!p.connect(r.to.clone(), r.from.clone()));
            assert!(!p.connect(r.from.clone(), r.from));
        }
        assert!(p.suggestions().is_empty());
        assert_eq!(before, sql(&p));
    }
    #[test]
    fn refresh_keeps_missing_fields_and_other_services() {
        let mut w = Workspace {
            project: Project::example(),
            ..Default::default()
        };
        let original = w.project.services[0].schema.clone();
        let other = serde_json::to_value(&w.project.services[1]).unwrap();
        let field = w
            .project
            .links
            .iter()
            .find(|l| l.to.service == 1)
            .unwrap()
            .to
            .clone();
        let mut m = original.clone();
        m.tables[0].columns[0].name = "new_id".into();
        w.apply(Command::Refresh(1, m));
        assert!(!w.project.services[0].contains(&field));
        w.project.validate().unwrap();
        assert_eq!(w.project.links.len(), 3);
        w.apply(Command::Refresh(1, original));
        assert!(w.project.services[0].contains(&field));
        assert_eq!(other, serde_json::to_value(&w.project.services[1]).unwrap());
        w.apply(Command::Remove(1));
        assert_eq!(w.project.links.len(), 2);
        w.project.validate().unwrap();
        w.project.links[0].to.service = 777;
        assert!(w.project.validate().is_err());
    }
}
