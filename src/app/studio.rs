use super::*;
mod comparison;
mod extensions;
use crate::{
    db::{Column, Link, UuidDefault},
    generate,
    store::{self, Library},
};
#[derive(Default)]
pub(super) struct Studio {
    pub(super) open_local: bool,
    extensions: extensions::Panel,
    compare: Option<comparison::Panel>,
    compared_db: Option<comparison::Source>,
    pub(super) trusted: bool,
    pub(super) drivers: Vec<(std::path::PathBuf, crate::plugins::Manifest)>,
    pub(super) creating: bool,
    pub(super) database: String,
    pub(super) profile: String,
    selected_profile: String,
    profile_query: String,
    pub(super) design: bool,
    pub(super) note: String,
    library: Library,
    project: String,
    projects: bool,
    edit: Option<(Model, usize)>,
    export: Option<(usize, String)>,
    uuid_override: Option<UuidDefault>,
    pub(super) dirty: bool,
    confirm: String,
    pub(super) remember: bool,
    pub(super) feedback: String,
    pub(super) closing: bool,
    comments: bool,
    incoming: Option<(String, Model)>,
    skipped: usize,
    file_message: Option<String>,
}
impl Studio {
    pub(super) fn layout_changed(&mut self) {
        if self.design {
            self.dirty = true;
        }
    }
}
impl App {
    fn schema_file(&mut self, save: bool) -> Result<(), String> {
        let Some(path) = crate::exchange::choose(save)? else {
            return Ok(());
        };
        if save {
            let name = if self.studio.design {
                self.studio.project.trim()
            } else {
                ""
            };
            crate::exchange::save(&path, name, &self.model)?;
            self.studio.file_message = Some(format!(
                "Схема сохранена в {}\nТаблиц: {}. Файл можно отправить другому пользователю Schema Studio.",
                path.display(),
                self.model.tables.len()
            ));
        } else {
            let (name, m, skipped) = crate::exchange::load(&path)?;
            self.studio.skipped = skipped;
            let name = if name.trim().is_empty() {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                name
            };
            self.studio.incoming = Some((name, m));
        }
        Ok(())
    }
    fn file_buttons(&mut self, ui: &mut Ui) -> bool {
        for (save, label) in [
            (true, "Поделиться схемой…"),
            (false, "Импорт .pgmap или .sql…"),
        ] {
            let resp = ui.button(label);
            if resp.clicked() {
                if let Err(e) = self.schema_file(save) {
                    self.studio.file_message = Some(e);
                }
                return true;
            }
            if save {
                resp.on_hover_text("Все таблицы и связи, без профилей, паролей и строк данных");
            }
        }
        false
    }
    pub(super) fn refresh_library(&mut self) {
        match Library::load() {
            Ok(lib) => self.studio.library = lib,
            Err(e) => self.studio.note = e,
        }
    }
    pub(super) fn capture_database(&mut self, model: &Model) -> bool {
        if self.studio.compare.is_none() {
            return false;
        }
        let name = if self.studio.profile.is_empty() {
            self.login.database.clone()
        } else {
            self.studio.profile.clone()
        };
        self.studio.compared_db = Some(comparison::Source::new(name, model.clone()));
        true
    }
    pub(super) fn open_connection(&mut self, creating: bool) {
        self.open_connection_mode(creating, false);
    }
    fn open_connection_mode(&mut self, creating: bool, compare: bool) {
        if self.studio.dirty && !creating && !compare {
            self.studio.projects = true;
            self.studio.note = "Сначала сохраните проект или сбросьте изменения".into();
            return;
        }
        if creating && let Err(e) = generate::sql(&self.model) {
            self.studio.note = e;
            return;
        }
        self.refresh_library();
        self.studio.creating = creating;
        self.studio.profile_query.clear();
        self.studio.confirm.clear();
        if self.studio.profile.is_empty() {
            self.studio.selected_profile.clear();
        }
        self.studio.trusted = false;
        self.studio.drivers = crate::plugins::installed(&self.studio.library)
            .into_iter()
            .filter_map(|p| {
                let m = crate::plugins::inspect(&p).ok()?;
                m.database().then_some((p, m))
            })
            .collect();
        if creating && (self.login.sqlite || self.login.adapter.is_some()) {
            self.login = Login::default();
            self.studio.profile.clear();
            self.studio.selected_profile.clear();
        }
        self.studio.feedback.clear();
        self.error.clear();
        self.dialog = true;
    }
    fn select_connection(&mut self, name: String) {
        let s = &mut self.studio;
        s.feedback.clear();
        s.confirm.clear();
        s.trusted = false;
        let result = if name.is_empty() {
            Ok(Login::default())
        } else {
            s.library.login(&name)
        };
        match result {
            Ok(l) if s.creating && (l.sqlite || l.adapter.is_some()) => {
                self.error = "Для создания базы выберите подключение PostgreSQL".into()
            }
            Ok(l) => {
                s.remember = !l.password.is_empty();
                self.login = l;
                s.selected_profile.clone_from(&name);
                s.profile = name;
                self.error.clear();
            }
            Err(e) => self.error = e,
        }
    }

    pub(super) fn connection_list(&mut self, ui: &mut Ui) {
        let s = &mut self.studio;
        let mut pick = None;
        ui.label(
            RichText::new(format!("Сохранённые · {}", s.library.profiles.len()))
                .strong()
                .color(MINT),
        );
        if ui
            .add_sized(
                [ui.available_width(), 32.],
                Button::new("+ Новое подключение"),
            )
            .clicked()
        {
            s.profile_query.clear();
            pick = Some(String::new());
        }
        if s.library.profiles.is_empty() {
            ui.add_space(8.);
            ui.weak("Здесь появятся ваши подключения.");
            ui.weak("Введите название справа и нажмите «Сохранить».");
        } else {
            ui.add(
                TextEdit::singleline(&mut s.profile_query)
                    .id(Id::new("connection-search"))
                    .desired_width(f32::INFINITY)
                    .hint_text("Поиск по названию")
                    .min_size(vec2(0., 26.)),
            );
            let query = s.profile_query.trim().to_lowercase();
            ScrollArea::vertical()
                .id_salt("saved-connections")
                .show(ui, |ui| {
                    let mut found = false;
                    for name in s
                        .library
                        .profiles
                        .keys()
                        .filter(|n| n.to_lowercase().contains(&query))
                    {
                        found = true;
                        let selected = name == &s.selected_profile;
                        let label = RichText::new(short(name, 23))
                            .color(if selected { MINT } else { INK })
                            .size(14.);
                        if ui
                            .add_sized(
                                [ui.available_width(), 32.],
                                SelectableLabel::new(selected, label),
                            )
                            .on_hover_text(name)
                            .clicked()
                        {
                            pick = Some(name.clone())
                        }
                    }
                    if !found {
                        ui.weak("Ничего не найдено");
                    }
                });
        }
        if let Some(name) = pick {
            self.select_connection(name);
        }
    }

    pub(super) fn connection_settings(&mut self, ui: &mut Ui) {
        let s = &mut self.studio;
        if !s.creating {
            let mut choice = None;
            let current = if self.login.sqlite {
                "SQLite"
            } else if let Some(p) = &self.login.adapter {
                s.drivers
                    .iter()
                    .find(|(path, _)| p == path)
                    .map(|(_, m)| m.name.as_str())
                    .unwrap_or("Адаптер недоступен")
            } else {
                "PostgreSQL"
            };
            ui.horizontal(|ui| {
                ui.add_sized([121., 24.], Label::new("Тип базы").halign(Align::Min));
                ComboBox::from_id_salt("database-driver")
                    .width(314.)
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(current == "PostgreSQL", "PostgreSQL · встроено")
                            .clicked()
                        {
                            choice = Some(Login::default());
                        }
                        if ui
                            .selectable_label(current == "SQLite", "SQLite · встроено")
                            .clicked()
                        {
                            choice = Some(Login {
                                sqlite: true,
                                database: String::new(),
                                ..Default::default()
                            });
                        }
                        for (path, m) in &s.drivers {
                            if ui
                                .selectable_label(
                                    self.login.adapter.as_ref() == Some(path),
                                    &m.name,
                                )
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                choice = Some(Login {
                                    adapter: Some(path.clone()),
                                    port: m.default_port.to_string(),
                                    user: String::new(),
                                    database: String::new(),
                                    ..Default::default()
                                });
                            }
                        }
                    });
            });
            if let Some(l) = choice
                && (l.sqlite != self.login.sqlite || l.adapter != self.login.adapter)
            {
                self.login = l;
                if !s.selected_profile.is_empty() {
                    s.profile.clear();
                }
                s.selected_profile.clear();
                s.confirm.clear();
                s.trusted = false;
                s.remember = false;
                s.feedback.clear();
                self.error.clear();
            }
        }

        ui.horizontal(|ui| {
            ui.add_sized([121., 24.], Label::new("Название").halign(Align::Min));
            if ui
                .add(
                    TextEdit::singleline(&mut s.profile)
                        .hint_text("Например, Магазин")
                        .desired_width(306.)
                        .min_size(vec2(0., 24.)),
                )
                .changed()
            {
                s.confirm.clear();
                s.feedback.clear();
            }
        });
        ui.separator();
    }

    pub(super) fn profile_actions(&mut self, ui: &mut Ui) {
        let s = &mut self.studio;
        let name = if s.selected_profile == s.profile {
            s.profile.clone()
        } else {
            s.profile.trim().to_owned()
        };
        let exists = s.library.profiles.contains_key(&name);
        let current = exists && name == s.selected_profile;
        let missing_password = s.remember && !self.login.sqlite && self.login.password.is_empty();
        let can_save = !name.is_empty() && (!exists || current) && !missing_password;
        let hint = if name.is_empty() {
            "Введите название подключения"
        } else if missing_password {
            "Введите пароль или снимите флажок «Запомнить пароль»"
        } else if !can_save {
            "Это имя занято. Выберите подключение слева или укажите другое имя."
        } else {
            "Сохранить параметры на этом устройстве"
        };
        if ui
            .add_enabled(
                can_save,
                Button::new(if current {
                    "Обновить"
                } else {
                    "Сохранить"
                }),
            )
            .on_disabled_hover_text(hint)
            .on_hover_text(hint)
            .clicked()
        {
            let mut login = self.login.clone();
            if !s.remember {
                login.password.clear();
            }
            match s.library.save_login(name.clone(), &login) {
                Ok(()) => {
                    s.feedback = "Сохранено".into();
                    s.selected_profile.clone_from(&name);
                    s.profile.clone_from(&name);
                    s.profile_query.clear();
                    s.confirm.clear();
                    self.error.clear();
                }
                Err(e) => self.error = e,
            }
        }
        if current {
            let label = format!("remove:{name}");
            let confirm = s.confirm == label;
            if ui
                .button(
                    RichText::new(if confirm {
                        "Точно удалить?"
                    } else {
                        "Удалить"
                    })
                    .color(Color32::LIGHT_RED),
                )
                .on_hover_text("Удалить сохранённое подключение с этого устройства")
                .clicked()
            {
                if confirm {
                    match s.library.remove_login(&name) {
                        Ok(()) => {
                            self.select_connection(String::new());
                            self.studio.feedback = "Удалено".into();
                        }
                        Err(e) => self.error = e,
                    }
                } else {
                    s.confirm = label
                }
            }
        }
    }
    fn start_design(&mut self, model: Model, name: String, dirty: bool) {
        self.model = model;
        self.schema = None;
        self.reset();
        self.studio.design = true;
        self.studio.project = name.clone();
        self.studio.dirty = dirty;
        self.title = if name.is_empty() {
            "Новый проект".into()
        } else {
            name
        };
        self.studio.projects = false;
        self.studio.note.clear();
        self.studio.confirm.clear();
    }
    fn edit_table(&mut self, id: Option<usize>) {
        self.studio.comments = self.model.dialect != "postgresql" && id.is_some();
        let mut m = self.model.clone();
        let i = id.unwrap_or_else(|| {
            m.tables.push(Table {
                comment: String::new(),
                schema: self.schema.clone().unwrap_or_else(|| "public".into()),
                name: String::new(),
                columns: vec![Column {
                    name: "id".into(),
                    ty: "bigint".into(),
                    pk: true,
                    required: true,
                    identity: true,
                    ..Default::default()
                }],
            });
            m.tables.len() - 1
        });
        self.studio.edit = Some((m, i));
        self.studio.feedback.clear();
        self.studio.confirm.clear();
    }
    pub(super) fn open_comments(&mut self, id: usize) {
        self.edit_table(Some(id));
        self.studio.comments = true;
    }
    fn show_export(&mut self, tab: usize) {
        let code = if tab == 3 {
            generate::prisma::render(&self.model, self.studio.uuid_override)
        } else if tab == 2 {
            generate::sql_export(&self.model, self.studio.uuid_override)
                .unwrap_or_else(|e| format!("-- {}", e.replace(['\r', '\n'], " ")))
        } else {
            generate::python(&self.model, tab == 0, self.studio.uuid_override)
        };
        self.studio.export = Some((tab, code));
        self.studio.feedback.clear();
    }
    pub(super) fn toolbar(&mut self, ctx: &Context) {
        if !self.tools_open {
            return;
        }
        let mut done = false;
        TopBottomPanel::top("work")
            .exact_height(if self.studio.design { 116. } else { 78. })
            .show(ctx, |ui| {
                ui.add_space(6.);
                ui.horizontal_top(|ui| {
                    ui.set_max_height(if self.studio.design { 91. } else { 54. });
                    ui.add_space(7.);
                    ui.vertical(|ui| {
                        ui.set_width(if self.studio.design { 310. } else { 286. });
                        ui.label(RichText::new("ПРОЕКТ").size(12.).color(DIM).strong());
                        ui.horizontal(|ui| {
                            ui.menu_button("Файл", |ui| {
                                if ui.button("Модели из кода…").clicked() {
                                    self.compare_open(true);
                                    done = true;
                                    ui.close_menu();
                                }
                                if ui.button("Открыть SQLite…").clicked() {
                                    self.open_connection(false);
                                    if self.dialog {
                                        match crate::exchange::choose_sqlite() {
                                            Ok(Some(p)) => {
                                                self.login = Login {
                                                    sqlite: true,
                                                    database: p.display().to_string(),
                                                    ..Default::default()
                                                };
                                                self.studio.profile.clear();
                                                self.studio.selected_profile.clear();
                                                self.studio.remember = false;
                                                self.studio.open_local = true;
                                            }
                                            Ok(None) => self.dialog = false,
                                            Err(e) => self.error = e,
                                        }
                                    }
                                    done = true;
                                    ui.close_menu();
                                }
                                if self.file_buttons(ui) {
                                    done = true;
                                    ui.close_menu();
                                }
                            });
                            if ui
                                .button(if self.studio.dirty {
                                    "Проекты *"
                                } else {
                                    "Проекты"
                                })
                                .clicked()
                            {
                                done = true;
                                self.refresh_library();
                                self.studio.projects = true;
                                self.studio.confirm.clear();
                            }
                            if self.studio.design && ui.button("Сохранить").clicked() {
                                self.studio.projects = true;
                                self.studio.confirm.clear();
                                done = true;
                            }
                            if !self.studio.design && ui.button("+ Новая схема").clicked()
                            {
                                self.start_design(Model::default(), String::new(), false);
                                self.edit_table(None);
                                done = true;
                            }
                        });
                        if self.studio.design {
                            ui.horizontal(|ui| {
                                if self.model.dialect == "postgresql"
                                    && ui.button("+ Таблица").clicked()
                                {
                                    done = true;
                                    self.edit_table(None)
                                }
                                if ui
                                    .add_enabled(
                                        self.selected.is_some(),
                                        Button::new(if self.model.dialect == "postgresql" {
                                            "Изменить"
                                        } else {
                                            "Комментарии"
                                        }),
                                    )
                                    .clicked()
                                {
                                    done = true;
                                    self.edit_table(self.selected)
                                }
                                if self.model.dialect == "postgresql"
                                    && ui.button("Создать БД…").clicked()
                                {
                                    self.open_connection(true);
                                    done = true;
                                }
                            });
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(230.);
                        ui.label(RichText::new("КОД И СХЕМЫ").size(12.).color(DIM).strong());
                        ui.horizontal(|ui| {
                            if ui.button("Модели из кода").clicked() {
                                self.compare_open(true);
                                done = true;
                            }
                            ui.menu_button("Экспорт", |ui| {
                                if self.model.dialect == "postgresql" {
                                    for (n, label) in
                                        ["Django", "SQLAlchemy", "SQL", "Prisma"].iter().enumerate()
                                    {
                                        if ui.button(*label).clicked() {
                                            self.studio.uuid_override = None;
                                            self.show_export(n);
                                            done = true;
                                            ui.close_menu();
                                        }
                                    }
                                    ui.separator();
                                } else if ui.button("Сохранить схему .pgmap").clicked()
                                {
                                    if let Err(e) = self.schema_file(true) {
                                        self.studio.file_message = Some(e);
                                    }
                                    done = true;
                                    ui.close_menu();
                                }
                                if ui.button("Генераторы из плагинов…").clicked()
                                {
                                    self.open_plugins();
                                    done = true;
                                    ui.close_menu();
                                }
                            });
                        });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.label(RichText::new("БАЗЫ ДАННЫХ").size(12.).color(DIM).strong());
                        ui.horizontal_wrapped(|ui| {
                            if ui.add(action("Подключения")).clicked() {
                                self.open_connection(false);
                                done = true;
                            }
                            if ui.button("Сравнить").clicked() {
                                self.compare_open(false);
                                done = true;
                            }
                            if ui.button("Плагины").clicked() {
                                self.open_plugins();
                                done = true;
                            }
                        });
                    });
                });
                ui.add_space(6.);
            });
        if done
            || (!ctx.memory(|m| m.any_popup_open()) && ctx.input(|i| i.key_pressed(Key::Escape)))
        {
            self.tools_open = false;
        }
    }
    pub(super) fn studio_dialogs(&mut self, ctx: &Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && (self.services.dirty
                || self.studio.dirty
                || self.studio.edit.is_some()
                || self.pending.is_some() && self.studio.creating)
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.studio.closing = true;
        }
        if self.studio.closing {
            Modal::new(Id::new("close")).show(ctx, |ui| {
                if self.pending.is_some() && self.studio.creating {
                    ui.label("Дождитесь завершения создания базы.");
                } else {
                    ui.heading("Есть несохранённые изменения");
                    if self.services.dirty {
                        ui.label("Карта микросервисов не сохранена.");
                    }
                    if ui.button("Выйти без сохранения").clicked() {
                        self.services.dirty = false;
                        self.studio.dirty = false;
                        self.studio.edit = None;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                if ui.button("Вернуться").clicked() {
                    self.studio.closing = false;
                }
            });
            return;
        }
        if self.dialog {
            return;
        }
        if self.plugins_dialog(ctx) {
            return;
        }
        if let Some(msg) = self.studio.file_message.clone() {
            Modal::new(Id::new("schema-result")).show(ctx, |ui| {
                ui.set_width(440.);
                ui.heading("Файл схемы");
                ui.label(msg);
                if ui.button("ОК").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.studio.file_message = None;
                }
            });
        } else if let Some((name, model)) = self.studio.incoming.take() {
            let mut open = false;
            let mut cancel = false;
            Modal::new(Id::new("schema-import")).show(ctx,|ui|{
                ui.set_width(446.);
                ui.heading("Импорт схемы");
                ui.strong(short(&name,60));
                ui.label(format!("Таблиц: {}   ·   Полей: {}   ·   Связей полей: {}",model.tables.len(),model.tables.iter().map(|t|t.columns.len()).sum::<usize>(),model.links.len()));
                ui.label("Схема откроется как отдельный проект. Импорт не подключается к серверу и не выполняет SQL.");
                if self.studio.skipped>0{ui.colored_label(GOLD,format!("Пропущено команд или параметров SQL: {}. Проверьте связи, ограничения, индексы и значения по умолчанию.",self.studio.skipped));}
                if self.studio.dirty{ui.colored_label(GOLD,"Несохранённые изменения текущего проекта будут потеряны.");}
                ui.horizontal(|ui|{
                    open=ui.add(action(if self.studio.dirty{"Открыть без сохранения"}else{"Открыть проект"})).clicked();
                    cancel=ui.button("Отмена").clicked()||ui.input(|i|i.key_pressed(Key::Escape));
                });
            });
            if open {
                let mut unique = name.clone();
                let mut i = 2;
                while self.studio.library.projects.contains_key(&unique) {
                    unique = format!("{name} ({i})");
                    i += 1;
                }
                self.start_design(model, unique, true);
                self.studio.note = "Импортировано. Сохраните проект в библиотеке.".into();
            } else if !cancel {
                self.studio.incoming = Some((name, model));
            }
        } else if self.studio.projects {
            Modal::new(Id::new("projects")).show(ctx, |ui| {
                ui.set_width(460.);
                ui.heading("Проекты схем");
                ui.horizontal(|ui|{self.file_buttons(ui);});
                ui.weak("В .pgmap входят все таблицы, связи и расположение. Без паролей и данных строк.");
                ui.separator();
                if self.studio.design {
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.studio.project).hint_text("Имя проекта"),
                        );
                        let name = self.studio.project.trim().to_string();
                        let key = format!("save:{name}");
                        let exists = self.studio.library.projects.contains_key(&name);
                        if ui
                            .add_enabled(
                                !name.is_empty(),
                                Button::new(if exists && self.studio.confirm == key {
                                    "Заменить?"
                                } else {
                                    "Сохранить"
                                }),
                            )
                            .clicked()
                        {
                            if exists && self.studio.confirm != key {
                                self.studio.confirm = key
                            } else {
                                match self.studio.library.change(|lib| {
                                    lib.projects.insert(name.clone(), self.model.clone());
                                }) {
                                    Ok(()) => {
                                        self.title = name;
                                        self.studio.dirty = false;
                                        self.studio.projects = false;
                                        self.studio.note = "Проект сохранён".into()
                                    }
                                    Err(e) => self.studio.note = e,
                                }
                            }
                        }
                    });
                    if self.studio.dirty && ui.button("Разрешить переход без сохранения").clicked()
                    {
                        self.studio.dirty = false;
                        self.studio.note.clear();
                    }
                }
                if !self.studio.note.is_empty() {
                    ui.colored_label(GOLD, &self.studio.note);
                }
                ui.separator();
                ui.add_enabled_ui(!self.studio.dirty, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("+ Пустой проект").clicked() {
                            self.start_design(Model::default(), String::new(), false)
                        }
                        if ui.button("Копия текущей структуры").clicked() {
                            self.start_design(self.model.clone(), String::new(), true)
                        }
                        if ui.button("Демо").clicked() {
                            self.model = db::demo();
                            self.title = "Демонстрация".into();
                            self.studio.design = false;
                            self.studio.projects = false;
                            self.schema = None;
                            self.reset();
                        }
                    });
                    ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                        for name in self
                            .studio
                            .library
                            .projects
                            .keys()
                            .cloned()
                            .collect::<Vec<_>>()
                        {
                            ui.horizontal(|ui| {
                                if ui.button(&name).clicked() {
                                    let m = self.studio.library.projects[&name].clone();
                                    self.start_design(m, name.clone(), false)
                                }
                                ui.weak(format!(
                                    "{} табл.",
                                    self.studio.library.projects[&name].tables.len()
                                ));
                                let key = format!("del:{name}");
                                if ui
                                    .button(if self.studio.confirm == key {
                                        "Подтвердить удаление"
                                    } else {
                                        "Удалить"
                                    })
                                    .clicked()
                                {
                                    if self.studio.confirm == key {
                                        if let Err(e) = self.studio.library.change(|lib| {
                                            lib.projects.remove(&name);
                                        }) {
                                            self.studio.note = e
                                        }
                                    } else {
                                        self.studio.confirm = key
                                    }
                                }
                            });
                        }
                    });
                });
                if ui.button("Закрыть").clicked() {
                    self.studio.projects = false
                }
            });
        } else if let Some((mut m, i)) = self.studio.edit.take() {
            let mut keep = true;
            Modal::new(Id::new("editor")).show(ctx,|ui|{
 ui.set_width(812.);
 ui.horizontal(|ui|{
     ui.heading(if m.dialect=="postgresql"{"Конструктор таблицы"}else{"Комментарии"});
     if m.dialect=="postgresql"{
     ui.selectable_value(&mut self.studio.comments,false,"Структура");
     ui.selectable_value(&mut self.studio.comments,true,"Комментарии");
     }
 });
 if m.dialect=="postgresql"{ui.horizontal(|ui|{
 ui.label("Схема");ui.add(TextEdit::singleline(&mut m.tables[i].schema).desired_width(150.));
 ui.label("Таблица");ui.text_edit_singleline(&mut m.tables[i].name);
 });}else{ui.strong(m.tables[i].label());}
 if self.studio.comments{
    if !self.studio.design{ui.colored_label(MINT,"При сохранении создаётся локальная копия. База на сервере не изменится.");}
    ScrollArea::vertical().id_salt("comments").max_height((ctx.screen_rect().height()-245.).max(140.)).show(ui,|ui|{
        ui.strong("Комментарий к таблице");
        ui.add(TextEdit::multiline(&mut m.tables[i].comment).desired_width(770.).desired_rows(2).hint_text("Назначение таблицы"));
        ui.separator();
        for c in &mut m.tables[i].columns{
            ui.horizontal(|ui|{ui.colored_label(BLUE,&c.name);ui.weak(&c.ty);});
            ui.add(TextEdit::multiline(&mut c.comment).desired_width(770.).desired_rows(1).hint_text("Описание поля"));
        }
    });
 }else{
 ui.weak("Для uuid выберите генератор Python или PostgreSQL. Для целых чисел доступна автонумерация.");
 let mut remove=None;
 ScrollArea::both().max_height((ctx.screen_rect().height()-275.).max(140.)).show(ui,|ui|{
 Grid::new("columns").striped(true).spacing([9.,8.]).show(ui,|ui|{
 for h in ["Поле","Тип PostgreSQL","PK","NOT NULL","Генерация","Ссылка на PK",""]{ui.strong(h);}ui.end_row();
 for j in 0..m.tables[i].columns.len(){
 let c=&mut m.tables[i].columns[j];
 ui.add(TextEdit::singleline(&mut c.name).desired_width(138.).min_size(vec2(132.,20.)));
 ui.horizontal(|ui|{
 ui.add(TextEdit::singleline(&mut c.ty).desired_width(110.));
 ComboBox::from_id_salt(("types",j)).width(32.).show_ui(ui,|ui|{
 for &ty in generate::TYPES{ui.selectable_value(&mut c.ty,ty.into(),ty);}
 });
 });
 ui.checkbox(&mut c.pk,"");ui.add_enabled(!c.pk&&!c.identity,Checkbox::new(&mut c.required,""));
 let integer=matches!(c.ty.as_str(),"bigint"|"integer"|"smallint");
 if !integer{c.identity=false;}
 let linked=m.links.iter().any(|l|l.from==i&&l.col==j);
 if c.ty.trim().eq_ignore_ascii_case("uuid")&&!linked {
     ComboBox::from_id_salt(("uuid",j)).width(116.).selected_text(c.uuid_default.label()).show_ui(ui,|ui|{
        for choice in UuidDefault::OPTIONS{ui.selectable_value(&mut c.uuid_default,choice,choice.detail());}
     }).response.on_hover_text(c.uuid_default.detail());
 }else{
     c.uuid_default=UuidDefault::Manual;
     if integer&&!linked {ui.checkbox(&mut c.identity,"Авто");}else{ui.weak("—");}
 }
 if c.pk||c.identity{c.required=true;}
 let current=m.links.iter().find(|l|l.from==i&&l.col==j).map(|l|(l.to,l.target));
 let mut next=current;
 let label=current.map(|(a,b)|format!("{}.{}",m.tables[a].label(),m.tables[a].columns[b].name)).unwrap_or_else(||"—".into());
 ComboBox::from_id_salt(("fk",j)).selected_text(short(&label,23)).width(191.).show_ui(ui,|ui|{
 ui.selectable_value(&mut next,None,"—");
 for (a,t) in m.tables.iter().enumerate(){
 if t.columns.iter().filter(|c|c.pk).count()!=1{continue}
 for (b,col) in t.columns.iter().enumerate().filter(|(_,c)|c.pk){
 ui.selectable_value(&mut next,Some((a,b)),format!("{}.{}",t.label(),col.name));
 }
 }
 });
 if next!=current{
 m.links.retain(|l|l.from!=i||l.col!=j);
 if let Some((to,target))=next{
 m.tables[i].columns[j].ty=m.tables[to].columns[target].ty.clone();
 m.tables[i].columns[j].identity=false;
 m.tables[i].columns[j].uuid_default=UuidDefault::Manual;
 let mut n=0;
 while m.links.iter().any(|l|l.name==format!("fk_{i}_{j}_{n}")){n+=1}
 m.links.push(Link{from:i,col:j,to,target,name:format!("fk_{i}_{j}_{n}")});
 }
 }
 if ui.button("×").clicked(){remove=Some(j)}
 ui.end_row();
 }
 });
 });
 if let Some(j)=remove{remove_item(&mut m,i,Some(j));}
 if ui.button("+ Добавить поле").clicked(){m.tables[i].columns.push(Column{ty:"text".into(),..Default::default()})}
 }
 if !self.studio.feedback.is_empty(){ui.colored_label(GOLD,&self.studio.feedback);}
 ui.separator();
 ui.horizontal(|ui|{
 let apply=ui.add(action("Применить")).clicked();
 if ui.button("Отмена").clicked(){keep=false;}
 let mut delete=false;
 if m.dialect=="postgresql"&&i<self.model.tables.len()&&ui.button(if self.studio.confirm=="delete"{"Удалить со связями?"}else{"Удалить таблицу"}).clicked(){
 if self.studio.confirm=="delete"{delete=true;remove_item(&mut m,i,None)}else{self.studio.confirm="delete".into()}
 }
 if apply||delete{
 if !delete&&m.dialect=="postgresql"{sync_references(&mut m,i);}
 if !delete&&let Err(e)=generate::sql(&m){
    if generate::sql(&self.model).is_ok()||self.model.tables.is_empty(){self.studio.feedback=e;return}
    if let Err(err)=crate::exchange::validate(&m){self.studio.feedback=err;return}
 }
 if !self.studio.design{self.studio.design=true;self.studio.project.clear();self.title="Копия структуры".into();}
 if m.dialect=="postgresql"{for t in &mut m.tables{for c in &mut t.columns{c.fk=false;}}}
 for l in &m.links{m.tables[l.from].columns[l.col].fk=true;}
 self.model=std::mem::take(&mut m);self.schema=None;self.reset();if !delete{self.selected=Some(i)}
 self.studio.dirty=true;self.studio.note.clear();keep=false;
 }
 });
 });
            if keep {
                self.studio.edit = Some((m, i))
            }
        } else if let Some((tab, code)) = self.studio.export.take() {
            let mut next = tab;
            let old_uuid = self.studio.uuid_override;
            let mut keep = true;
            Modal::new(Id::new("export")).show(ctx,|ui|{
 ui.set_width((ctx.screen_rect().width()-100.).min(970.));
 ui.horizontal(|ui|{
 for (i,name) in ["Django","SQLAlchemy","SQL","Prisma"].iter().enumerate(){ui.selectable_value(&mut next,i,*name);}
 ui.separator();
 if ui.button("Копировать").clicked(){ctx.copy_text(code.clone());self.studio.feedback="Скопировано".into();}
 if ui.button("Сохранить файл").clicked(){self.studio.feedback=store::export(["models.py","sqlalchemy_models.py","schema.sql","schema.prisma"][tab],&code).unwrap_or_else(|e|e);}
 ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
     if ui.add_sized([30., 28.], Button::new(RichText::new("×").size(20.)).frame(false))
         .on_hover_text("Закрыть").clicked() {
         keep=false;
     }
 });
 });
 if self.model.tables.iter().flat_map(|t|&t.columns).any(|c|c.pk&&!c.fk&&c.ty.trim().eq_ignore_ascii_case("uuid")){
    ui.horizontal(|ui|{
        ui.label("UUID для первичных ключей");
        ComboBox::from_id_salt("uuid-export").width(339.).selected_text(self.studio.uuid_override.map_or("По проекту",UuidDefault::detail)).show_ui(ui,|ui|{
            ui.selectable_value(&mut self.studio.uuid_override,None,"По проекту");
            for choice in UuidDefault::OPTIONS{ui.selectable_value(&mut self.studio.uuid_override,Some(choice),choice.detail());}
        });
        ui.weak("Только для экспорта, включая SQL");
    });
    if self.studio.uuid_override.is_some_and(|v|v.server().is_some()){ui.colored_label(GOLD,"Для существующей БД проверьте DEFAULT у столбцов. Экспорт не меняет базу.");}
 }
 if tab==3{ui.weak("Добавьте модели в схему Prisma с PostgreSQL datasource. Проверьте schemas и пометки REVIEW.");}else{ui.weak("Все таблицы проекта. В Python проверьте пометки REVIEW и SKIPPED. SQL содержит только структуру.");}
 if !self.studio.feedback.is_empty(){ui.colored_label(MINT,&self.studio.feedback);}
 ScrollArea::both().max_height(ctx.screen_rect().height()*0.65).show(ui,|ui|{ui.add(TextEdit::multiline(&mut code.as_str()).code_editor().desired_width(f32::INFINITY));});
 });
            if keep {
                if next != tab || old_uuid != self.studio.uuid_override {
                    self.show_export(next)
                } else {
                    self.studio.export = Some((tab, code))
                }
            }
        }
    }
}
fn sync_references(m: &mut Model, table: usize) {
    let mut pending = vec![table];
    let mut seen = std::collections::HashSet::new();
    while let Some(i) = pending.pop() {
        for l in m.links.iter().filter(|l| l.to == i) {
            let ty = m.tables[i].columns[l.target].ty.clone();
            let field = &mut m.tables[l.from].columns[l.col];
            if field.ty != ty && seen.insert((l.from, l.col)) {
                field.ty = ty;
                field.identity = false;
                field.uuid_default = UuidDefault::Manual;
                if field.pk {
                    pending.push(l.from);
                }
            }
        }
    }
}
fn remove_item(m: &mut Model, i: usize, column: Option<usize>) {
    if let Some(j) = column {
        m.tables[i].columns.remove(j);
        m.links
            .retain(|l| !(l.from == i && l.col == j || l.to == i && l.target == j));
        for l in &mut m.links {
            if l.from == i && l.col > j {
                l.col -= 1
            }
            if l.to == i && l.target > j {
                l.target -= 1
            }
        }
    } else {
        if m.positions.len() == m.tables.len() {
            m.positions.remove(i);
        }
        m.tables.remove(i);
        m.links.retain(|l| l.from != i && l.to != i);
        for l in &mut m.links {
            if l.from > i {
                l.from -= 1
            }
            if l.to > i {
                l.to -= 1
            }
        }
    }
}

#[test]
fn editor_and_previews() {
    let ctx = Context::default();
    let mut app = App::default();
    app.start_design(db::demo(), "sample".into(), true);
    app.edit_table(Some(1));
    let frame = |app: &mut App| {
        let result = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 820.))),
                ..Default::default()
            },
            |ctx| {
                app.toolbar(ctx);
                app.connection(ctx);
                app.studio_dialogs(ctx);
            },
        );
        assert!(!result.shapes.is_empty());
    };
    frame(&mut app);
    frame(&mut app);
    let (mut m, _) = app.studio.edit.take().unwrap();
    m.tables[1].columns[0].ty = "uuid".into();
    m.tables[1].columns[0].identity = false;
    sync_references(&mut m, 1);
    assert_eq!(m.tables[2].columns[1].ty, "uuid");
    assert_eq!(m.tables[3].columns[1].ty, "uuid");
    remove_item(&mut m, 1, Some(1));
    assert_eq!(m.links.len(), 4);
    remove_item(&mut m, 1, None);
    assert_eq!(m.links.len(), 2);
    generate::sql(&m).unwrap();
    for i in 0..3 {
        app.show_export(i);
        frame(&mut app);
    }
    app.studio.export = None;
    app.open_connection(true);
    frame(&mut app);
    assert!(app.dialog && app.studio.creating);
}

#[test]
fn connections_fit_small_window_and_close() {
    let ctx = Context::default();
    let mut app = App {
        dialog: true,
        ..Default::default()
    };
    app.login.password = "temporary".into();
    app.error = "Ошибка подключения ".repeat(50);
    for n in 0..50 {
        app.studio
            .library
            .profiles
            .insert(format!("Сервер {n:02}"), vec![]);
    }
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(920., 580.));
    let frame = |app: &mut App, events| {
        ctx.run(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| app.connection(ctx),
        )
    };
    for _ in 0..3 {
        let _ = frame(&mut app, vec![]);
    }
    let output = frame(&mut app, vec![]);
    let locate = |text: &str| {
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == text => {
                    let r = t.visual_bounding_rect();
                    assert!(
                        screen.contains_rect(r) && s.clip_rect.contains(r.center()),
                        "{text} {r:?} {:?}",
                        s.clip_rect
                    );
                    Some(r.center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {text}"))
    };
    let pos = locate("×");
    let connect = locate("Подключиться");
    assert!(pos.x > connect.x && pos.y < connect.y);
    assert!(locate("Сервер 00").x < locate("Название").x);
    let _ = frame(&mut app, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let _ = frame(
            &mut app,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    assert!(!app.dialog && app.login.password.is_empty());
}

#[test]
fn new_connection_clears_saved_details() {
    let mut app = App::default();
    app.login.sqlite = true;
    app.login.database = "example.sqlite".into();
    app.studio.profile = "Example".into();
    app.studio.trusted = true;
    app.select_connection(String::new());
    assert!(!app.login.sqlite && !app.studio.trusted);
    assert!(app.studio.profile.is_empty() && app.studio.selected_profile.is_empty());
}
