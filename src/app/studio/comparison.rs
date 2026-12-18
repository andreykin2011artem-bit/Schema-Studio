use super::*;
use crate::{
    compare::{self, Change, Mark},
    exchange, models, plugins,
};
use std::path::PathBuf;

#[derive(Clone)]
pub(super) struct Source {
    pub name: String,
    pub model: Model,
    pub warnings: Vec<String>,
    code: Option<PathBuf>,
}
impl Source {
    pub fn new(name: String, model: Model) -> Self {
        Self {
            name,
            model,
            warnings: vec![],
            code: None,
        }
    }
}
fn color(mark: Mark) -> Color32 {
    match mark {
        Mark::Add => MINT,
        Mark::Remove => Color32::LIGHT_RED,
        Mark::Edit => GOLD,
        Mark::Relation => BLUE,
    }
}

#[derive(Default)]
pub(super) struct Panel {
    base: Option<Source>,
    target: Option<Source>,
    view: Option<Box<App>>,
    changes: Vec<Change>,
    pg: bool,
    query: String,
    filter: Option<Mark>,
    preview: bool,
    format: usize,
    code_path: String,
    folder: bool,
    code_mode: bool,
    loading: Option<Receiver<Result<Source, String>>>,
    message: String,
    migration_plugins: Vec<(String, PathBuf)>,
    plugin_job: Option<Receiver<Result<plugins::Output, String>>>,
    output: Option<plugins::Output>,
    output_file: usize,
}

impl App {
    pub(in crate::app) fn compare_open(&mut self, code: bool) {
        self.refresh_library();
        let plugins = self
            .studio
            .library
            .plugins
            .iter()
            .filter_map(|p| {
                let m = plugins::inspect(p).ok()?;
                (m.migration() && m.accepts("postgresql")).then(|| (m.name, p.clone()))
            })
            .collect();
        self.studio.compare = Some(Panel {
            base: Some(Source::new(self.title.clone(), self.model.clone())),
            code_mode: code,
            migration_plugins: plugins,
            ..Default::default()
        });
    }

    pub(in crate::app) fn compare_screen(&mut self, ctx: &Context) -> bool {
        let Some(mut panel) = self.studio.compare.take() else {
            return false;
        };
        if self.dialog {
            self.studio.compare = Some(panel);
            self.connection(ctx);
            return true;
        }
        if let Some(source) = self.studio.compared_db.take() {
            panel.load(source);
        }
        if let Some(rx) = &panel.loading {
            match rx.try_recv() {
                Ok(result) => {
                    panel.loading = None;
                    match result {
                        Ok(s) => panel.load(s),
                        Err(e) => panel.message = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    panel.loading = None;
                    panel.message = "Ошибка чтения моделей".into();
                }
                _ => {}
            }
        }
        if let Some(rx) = &panel.plugin_job {
            match rx.try_recv() {
                Ok(result) => {
                    panel.plugin_job = None;
                    match result {
                        Ok(o) => {
                            panel.output = Some(o);
                            panel.output_file = 0;
                        }
                        Err(e) => panel.message = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    panel.plugin_job = None;
                    panel.message = "Ошибка плагина".into();
                }
                _ => {}
            }
        }
        let mut close = false;
        let mut open = false;
        TopBottomPanel::top("diff-head").show(ctx, |ui| {
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.heading(if panel.preview {
                    "Миграция"
                } else if panel.target.is_none() && panel.code_mode {
                    "Модели из кода"
                } else {
                    "Сравнение схем"
                });
                let a = panel.base.as_ref().unwrap();
                ui.colored_label(MINT, short(&a.name, 22))
                    .on_hover_text(&a.name);
                if let Some(b) = &panel.target {
                    let (rect, _) = ui.allocate_exact_size(vec2(20., 14.), Sense::hover());
                    ui.painter()
                        .arrow(rect.left_center(), vec2(18., 0.), Stroke::new(1.6, DIM));
                    ui.colored_label(BLUE, short(&b.name, 22))
                        .on_hover_text(&b.name);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui
                        .add_sized([34., 30.], Button::new(RichText::new("×").size(22.)))
                        .on_hover_text("Вернуться к исходной схеме")
                        .clicked();
                    if panel.target.is_some() && !panel.preview {
                        open = ui
                            .button("Открыть как проект")
                            .on_hover_text("Открыть схему справа от стрелки как отдельный проект")
                            .clicked();
                        if ui.button("Поменять местами").clicked() {
                            panel.loading = None;
                            let other = panel.base.take().unwrap();
                            panel.base = panel.target.take();
                            panel.load(other);
                        }
                    }
                });
            });
            ui.add_space(5.);
        });
        if panel.target.is_some() {
            TopBottomPanel::top("diff-tools").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Сравнить с…").clicked() {
                        panel.loading = None;
                        panel.view = None;
                        panel.target = None;
                        panel.preview = false;
                        panel.message.clear();
                        panel.output = None;
                        panel.plugin_job = None;
                        return;
                    }
                    if let Some(path) = panel.target.as_ref().and_then(|s| s.code.clone()) {
                        if panel.loading.is_some() {
                            ui.spinner();
                        } else if ui
                            .button("Обновить из кода")
                            .on_hover_text("Заново прочитать модели и сбросить выбор изменений")
                            .clicked()
                        {
                            panel.read_code(path, ctx);
                        }
                    }
                    ui.selectable_value(&mut panel.preview, false, "Диаграмма");
                    if panel.pg {
                        ui.selectable_value(&mut panel.preview, true, "Миграция");
                    } else {
                        ui.colored_label(DIM, "Для этих источников доступно только сравнение");
                    }
                    ui.separator();
                    for (mark, name) in [
                        (Mark::Add, "+ Новые"),
                        (Mark::Remove, "− Удалены"),
                        (Mark::Edit, "~ Изменены"),
                        (Mark::Relation, "Связи"),
                    ] {
                        let count = panel.changes.iter().filter(|c| c.mark == mark).count();
                        if ui
                            .selectable_label(
                                panel.filter == Some(mark),
                                RichText::new(format!("{name} {count}")).color(color(mark)),
                            )
                            .clicked()
                        {
                            panel.filter = if panel.filter == Some(mark) {
                                None
                            } else {
                                Some(mark)
                            };
                        }
                    }
                });
            });
        }
        if !panel.message.is_empty() {
            TopBottomPanel::bottom("compare-message").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("×").clicked() {
                        panel.message.clear();
                    }
                    ui.colored_label(GOLD, short(&panel.message, 112))
                        .on_hover_text(&panel.message);
                });
            });
        }
        if panel.target.is_none() {
            CentralPanel::default().show(ctx,|ui|{
                ui.add_space(((ui.available_height()-460.)*0.3).max(12.));
                ui.horizontal(|ui|{
                    ui.add_space(((ui.available_width()-690.)/2.).max(0.));
                    ui.vertical(|ui|{
                        ui.set_width(660.);
                        ui.colored_label(MINT,"ИСТОЧНИК ДАННЫХ");ui.label(RichText::new("С чем сравнить открытую схему?").size(24.).strong());
                        ui.colored_label(DIM,"Выберите вторую версию схемы. Сравнение не изменяет базу данных.");
                        ui.add_space(10.);
                        ui.add_enabled_ui(panel.loading.is_none(),|ui|{
                            ui.horizontal(|ui|{
                                if ui.add_sized([163.,38.],Button::new("Другая база…")).clicked(){self.open_connection_mode(false,true);}
                                if ui.add_sized([198.,38.],Button::new("Файл .pgmap или .sql…")).clicked(){
                                    match exchange::choose(false).and_then(|path|path.map(|p|exchange::load(&p).map(|(n,m,skip)|{
                                        let mut s=Source::new(if n.is_empty(){p.file_stem().unwrap_or_default().to_string_lossy().into()}else{n},m);
                                        if skip>0{s.warnings.push(format!("SQL: пропущено команд или параметров: {skip}"));}
                                        s
                                    })).transpose()){
                                        Ok(Some(s))=>panel.load(s),Ok(None)=>{},Err(e)=>panel.message=e,
                                    }
                                }
                                ui.menu_button("Проект из библиотеки",|ui|{
                                    if self.studio.library.projects.is_empty(){ui.colored_label(DIM,"Нет сохранённых проектов");}
                                    for (name,m) in &self.studio.library.projects{
                                        if ui.button(name).clicked(){panel.load(Source::new(name.clone(),m.clone()));ui.close_menu();}
                                    }
                                });
                            });
                            if self.title=="Демонстрация"
                                && ui.link("Пример из комплекта · сравнить магазин с новой версией моделей").clicked() {
                                    match models::shop_demo() {
                                        Ok(sample) => panel.load(Source {
                                            name: "Магазин · новые модели".into(),
                                            model: sample.model,
                                            warnings: sample.warnings,
                                            code: None,
                                        }),
                                        Err(error) => panel.message = error,
                                    }
                            }
                            ui.add_space(14.);
                            Frame::new().fill(CARD).stroke(Stroke::new(1.,EDGE)).inner_margin(18.).corner_radius(10.).show(ui,|ui|{
                                ui.set_width(620.);
                                ui.label(RichText::new("Модели из кода").size(18.).strong());ui.colored_label(BLUE,"Django   /   SQLAlchemy   /   Prisma");
                                ui.label("Укажите путь к папке проекта или выберите файл .py или .prisma.");
                                ui.horizontal(|ui|{
                                    ui.add(TextEdit::singleline(&mut panel.code_path).desired_width(465.).hint_text("Путь к файлу или папке"));
                                    if ui.button("Обзор…").clicked(){match exchange::choose_models(){Ok(Some(p))=>panel.code_path=p.display().to_string(),Ok(None)=>{},Err(e)=>panel.message=e}}
                                });
                                ui.checkbox(&mut panel.folder,"Включить остальные модели из папки выбранного файла");
                                ui.colored_label(DIM,"Код проекта не запускается. Все файлы обрабатываются локально.");
                                if ui.add_enabled(!panel.code_path.trim().is_empty(),action("Прочитать модели")).clicked(){
                                    let mut path=PathBuf::from(panel.code_path.trim().trim_matches('"'));
                                    if panel.folder && path.is_file(){path.pop();}
                                    panel.read_code(path,ctx);
                                }
                            });
                        });
                        if panel.loading.is_some(){ui.spinner();}
                        ui.colored_label(DIM,"После сравнения нажмите «Открыть как проект», чтобы отредактировать вторую схему.");
                    });
                });
            });
        } else {
            panel.results(ctx);
        }
        if open {
            let s = panel.target.take().unwrap();
            self.studio.incoming = Some((s.name, s.model));
            self.studio.skipped = 0;
        } else if !close && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.studio.compare = Some(panel);
        }
        true
    }
}
impl Panel {
    fn read_code(&mut self, path: PathBuf, ctx: &Context) {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.message.clear();
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = models::load(&path).map(|s| Source {
                name,
                model: s.model,
                warnings: s.warnings,
                code: Some(path),
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn load(&mut self, s: Source) {
        let a = self.base.as_ref().unwrap();
        match compare::diff(&a.model, &s.model) {
            Err(e) => self.message = e,
            Ok(plan) => {
                let mut view = App {
                    model: plan.graph,
                    ..Default::default()
                };
                for c in &plan.changes {
                    let tint = color(c.mark);
                    view.marks.entry((c.table, None)).or_insert(tint);
                    for &j in &c.columns {
                        view.marks.entry((c.table, Some(j))).or_insert(tint);
                    }
                    if c.columns.is_empty() && matches!(c.mark, Mark::Remove | Mark::Add) {
                        view.marks.insert((c.table, None), tint);
                        for j in 0..view.model.tables[c.table].columns.len() {
                            view.marks.insert((c.table, Some(j)), tint);
                        }
                    }
                }
                self.pg = plan.postgres;
                self.target = Some(s);
                self.view = Some(Box::new(view));
                self.changes = plan.changes;
                self.query.clear();
                self.message.clear();
                self.filter = None;
                self.preview = false;
                self.output = None;
                self.plugin_job = None;
            }
        }
    }

    fn results(&mut self, ctx: &Context) {
        let a = self.base.as_ref().unwrap();
        let b = self.target.as_ref().unwrap();
        let view = self.view.as_mut().unwrap();
        let mut changed = false;
        SidePanel::left("changes").default_width(335.).width_range(280. ..=440.).show(ctx,|ui|{
            ui.add_space(6.);
            ui.horizontal(|ui|{
                ui.strong(format!("Изменения · {}",self.changes.len()));
                if !self.preview && ui.button("Вписать").clicked(){view.fit=true;}
            });
            let warnings=a.warnings.len()+b.warnings.len();
            if warnings>0{
                ui.collapsing(RichText::new(format!("Проверить при импорте · {warnings}")).color(GOLD),|ui|{
                    ScrollArea::vertical().id_salt("warnings").max_height(92.).show(ui,|ui|{
                        for src in [a,b]{for text in &src.warnings{ui.label(format!("{} · {text}",src.name));}}
                    });
                });
            }
            ui.add(TextEdit::singleline(&mut self.query).desired_width(f32::INFINITY).hint_text("Таблица или поле"));
            if self.pg{
                ui.horizontal(|ui|{
                    if ui.button("По умолчанию").on_hover_text("Выбрать добавления без обязательных полей, комментарии и новые связи").clicked(){
                        for c in &mut self.changes{c.selected=!c.risky&&!c.sql.is_empty();}
                        changed=true;
                    }
                    if ui.button("Снять все").clicked(){for c in &mut self.changes{c.selected=false;}changed=true;}
                });
            }
            ui.separator();
            if self.changes.is_empty(){ui.colored_label(MINT,"В сравниваемых свойствах отличий нет");}
            let query=self.query.to_lowercase();
            let mut last=None;
            ScrollArea::vertical().id_salt("changes").show(ui,|ui|{
                for c in &mut self.changes{
                    let name=view.model.tables[c.table].label();
                    if self.filter.is_some_and(|x|x!=c.mark)||!format!("{name} {}",c.text).to_lowercase().contains(&query){continue}
                    if last!=Some(c.table){
                        ui.add_space(6.);
                        if ui.selectable_label(view.selected==Some(c.table),RichText::new(name).strong()).clicked(){
                            view.focus=Some(c.table);view.selected=Some(c.table);self.preview=false;
                        }
                        last=Some(c.table);
                    }
                    ui.horizontal_top(|ui|{
                        if self.pg{
                            changed|=ui.add_enabled(!c.sql.is_empty(),Checkbox::without_text(&mut c.selected)).on_disabled_hover_text("Это изменение нужно перенести вручную").changed();
                        }
                        let prefix=if self.pg && c.sql.is_empty(){"Вручную · "}else if c.risky{"Проверить · "}else{""};
                        if ui.add(Label::new(RichText::new(format!("{prefix}{}",c.text)).color(color(c.mark))).wrap().sense(Sense::click())).on_hover_text(c.sql.join("\n")).clicked(){
                            view.focus=Some(c.table);view.selected=Some(c.table);self.preview=false;
                        }
                    });
                }
            });
        });
        if changed {
            self.output = None;
            self.plugin_job = None;
            self.message.clear();
        }
        CentralPanel::default().frame(Frame::NONE.fill(PANEL).inner_margin(8.)).show(ctx,|ui|{
            if !self.preview{view.canvas(ui,1.);return;}
            ui.label(format!("Выбрано изменений: {} из {}",self.changes.iter().filter(|c|c.selected).count(),self.changes.len()));
            ui.horizontal_wrapped(|ui|{
                for (i,label) in ["PostgreSQL","Django","Alembic"].iter().enumerate(){
                    if ui.selectable_value(&mut self.format,i,*label).clicked(){self.output=None;self.plugin_job=None;}
                }
                if !self.migration_plugins.is_empty(){
                    ui.menu_button("Плагины",|ui|{
                        for (name,path) in &self.migration_plugins{
                            if ui.button(name).on_hover_text(path.display().to_string()).clicked(){
                                let data=serde_json::to_vec(&serde_json::json!({"apiVersion":1,"operation":"migrate","dialect":"postgresql","before":a.model,"after":b.model,"statements":compare::statements(&self.changes)})).unwrap();
                                let path=path.clone();let ctx=ctx.clone();let(tx,rx)=mpsc::channel();
                                self.plugin_job=Some(rx);self.output=None;
                                std::thread::spawn(move||{let _=tx.send(plugins::migrate(&path,data));ctx.request_repaint();});
                                ui.close_menu();
                            }
                        }
                    });
                }
            });
            ui.colored_label(GOLD,"Черновик. Проверьте зависимости, имена ограничений и данные. Переименование выглядит как удаление и добавление. SQL не выполняется.");
            if self.format!=0{ui.colored_label(DIM,"Вставьте в миграцию проекта. Зависимости, состояние ORM и откат настройте вручную.");}
            if self.plugin_job.is_some(){ui.spinner();return;}
            let statements=compare::statements(&self.changes);
            let mut code=compare::migration(&self.changes,self.format);
            let mut filename=["migration.sql","migration_django.py","migration_alembic.py"][self.format].to_owned();
            if let Some(out)=&self.output{
                ComboBox::from_id_salt("migration-file").selected_text(&out.files[self.output_file].name).show_ui(ui,|ui|{
                    for (n,f) in out.files.iter().enumerate(){ui.selectable_value(&mut self.output_file,n,&f.name);}
                });
                code.clone_from(&out.files[self.output_file].content);filename.clone_from(&out.files[self.output_file].name);
                for w in &out.warnings{ui.colored_label(GOLD,w);}
            }
            if code.is_empty(){ui.label("Отметьте изменения слева для генерации миграции.");return}
            ui.horizontal(|ui|{
                ui.label(format!("Команд · {}",statements.len()));
                if ui.button("Копировать").clicked(){ctx.copy_text(code.clone());self.message="Скопировано".into();}
                if ui.add(action("Сохранить файл")).clicked(){self.message=store::export(&filename,&code).unwrap_or_else(|e|e);}
            });
            ui.separator();
            ScrollArea::both().show(ui,|ui|{ui.add(TextEdit::multiline(&mut code.as_str()).code_editor().desired_width(f32::INFINITY));});
        });
    }
}

#[test]
fn comparison_screen() {
    let ctx = Context::default();
    let mut app = App::default();
    app.compare_open(false);
    let frame = |app: &mut App| {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920., 580.))),
                ..Default::default()
            },
            |ctx| {
                assert!(app.compare_screen(ctx));
            },
        );
        assert!(!out.shapes.is_empty());
    };
    frame(&mut app);
    let mut target = app.model.clone();
    target.tables[0].columns[1].ty = "varchar(20)".into();
    target.tables[0].columns.pop();
    app.studio.compared_db = Some(Source::new("v2".into(), target));
    frame(&mut app);
    frame(&mut app);
    let panel = app.studio.compare.as_mut().unwrap();
    assert_eq!(panel.changes.len(), 2);
    assert_eq!(
        panel.view.as_ref().unwrap().marks[&(0, Some(3))],
        color(Mark::Remove)
    );
    assert_eq!(app.model.tables[0].columns[1].ty, "text");
    panel.changes[0].selected = true;
    panel.preview = true;
    frame(&mut app);
}
