use super::*;
use crate::plugins::{self, Manifest, Output};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Panel {
    open: bool,
    entries: Vec<(Option<PathBuf>, Result<Manifest, String>)>,
    pending: Option<Receiver<Result<Output, String>>>,
    result: Option<Output>,
    index: usize,
    status: String,
    error: String,
    active: String,
}
impl App {
    pub(in crate::app) fn open_plugins(&mut self) {
        self.refresh_library();
        self.studio.extensions = Panel {
            open: true,
            ..Default::default()
        };
        self.studio.extensions.reload(&self.studio.library);
    }
    pub(super) fn plugins_dialog(&mut self, ctx: &Context) -> bool {
        let s = &mut self.studio;
        let panel = &mut s.extensions;
        if !panel.open {
            return false;
        }
        if let Some(rx) = &panel.pending {
            match rx.try_recv() {
                Ok(result) => {
                    panel.pending = None;
                    match result {
                        Ok(out) => {
                            panel.result = Some(out);
                            panel.index = 0;
                        }
                        Err(e) => panel.error = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    panel.pending = None;
                    panel.error = "Поток генератора завершился".into()
                }
                _ => {}
            }
        }
        Modal::new(Id::new("plugins")).show(ctx,|ui|{
 let preview=panel.result.is_some();
 ui.set_width((ctx.screen_rect().width()-96.).min(if preview{995.}else{748.}));
 ui.horizontal(|ui|{
 ui.heading(if preview{format!("Результат · {}",short(&panel.active,33))}else{"Плагины · генераторы и адаптеры БД".into()});
 ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
 if ui.add_enabled(panel.pending.is_none(),Button::new(RichText::new("×").size(21.)).frame(false)).on_hover_text("Закрыть").clicked(){panel.open=false;}
 });
 });
 if panel.pending.is_none()&&ui.input(|i|i.key_pressed(Key::Escape)){panel.open=false;}
 ui.separator();
 if let Some(out)=&panel.result{
 let mut back=false;
 ui.horizontal(|ui|{
 back=ui.button("К плагинам").clicked();
 ComboBox::from_id_salt("generated-files").selected_text(short(&out.files[panel.index].name,27)).width(224.).show_ui(ui,|ui|{
 for (i,f) in out.files.iter().enumerate(){ui.selectable_value(&mut panel.index,i,&f.name);}
 });
 if ui.button("Копировать").clicked(){ctx.copy_text(out.files[panel.index].content.clone());panel.status="Скопировано".into();}
 if ui.add(action("Сохранить всё")).clicked(){match plugins::save(out){Ok(dir)=>panel.status=dir.display().to_string(),Err(e)=>panel.error=e}}
 });
 if !out.warnings.is_empty(){ui.collapsing(format!("Предупреждения ({})",out.warnings.len()),|ui|{
 ScrollArea::vertical().id_salt("plugin-warnings").max_height(92.).show(ui,|ui|{for msg in &out.warnings{ui.colored_label(GOLD,msg);}});
 });}
 ScrollArea::both().id_salt(("generated-code",panel.index)).max_height(ctx.screen_rect().height()*0.57).show(ui,|ui|{
 ui.add(TextEdit::multiline(&mut out.files[panel.index].content.as_str()).code_editor().desired_width(f32::INFINITY));
 });
 if back{panel.result=None;panel.status.clear();panel.error.clear();}
 }else{
 ui.label(format!("Генератор получает схему без реквизитов ({} таблиц). Адаптер БД выбирается в «Подключиться» и получает реквизиты только с вашего разрешения.",self.model.tables.len()));
 ui.colored_label(GOLD,"Запускайте только доверенные плагины. Они выполняются с правами вашей учётной записи и могут обращаться к файлам и сети.");
 ui.add_enabled_ui(panel.pending.is_none(),|ui|{
 ui.horizontal(|ui|{
 if ui.add(action("+ Подключить plugin.json")).clicked(){
 let result=crate::exchange::choose_plugin().and_then(|path|{
 if let Some(path)=path{plugins::inspect(&path)?;
 s.library.change(|lib|{if !lib.plugins.contains(&path){lib.plugins.push(path);}})?;
 panel.reload(&s.library);
 panel.status="Плагин подключён. Проверьте путь перед запуском.".into();
 } Ok(())
 });
 if let Err(e)=result{panel.error=e}
 }
 if ui.button("Обновить").clicked(){panel.reload(&s.library);}
 ui.weak("Node.js, Python или EXE");
 });
 let mut remove=None;
 ScrollArea::vertical().max_height(ctx.screen_rect().height()*0.44).show(ui,|ui|{
 for (path,manifest) in &panel.entries{
 Frame::new().fill(CARD).corner_radius(6.).inner_margin(12.).show(ui,|ui|{
 ui.set_width(ui.available_width());
 let origin=path.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"Пример в комплекте · требуется Node.js в PATH".into());
 ui.horizontal(|ui|{
 if let Ok(m)=manifest{
 ui.strong(short(&m.name,32));ui.colored_label(MINT,short(&m.version,12));ui.weak(format!("{} · {}",m.runtime,short(&m.entry,24)));
 }else{ui.colored_label(GOLD,"Плагин недоступен");}
 ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
 if let Ok(m)=manifest && m.database(){ui.colored_label(MINT,"Адаптер БД");}
 if let Ok(m)=manifest && m.migration(){ui.colored_label(BLUE,"Сравнить → Миграция");}
 if let Ok(m)=manifest && !m.database() && !m.migration() && ui.add_enabled(m.accepts(&self.model.dialect),Button::new("Запустить")).on_disabled_hover_text("СУБД не поддерживается").clicked(){
 let (tx,rx)=mpsc::channel();
 panel.pending=Some(rx);panel.error.clear();panel.status.clear();panel.active=m.name.clone();
 let model=self.model.clone();let path=path.clone();let ctx=ctx.clone();
 std::thread::spawn(move||{let _=tx.send(plugins::run(path.as_deref(),&model));ctx.request_repaint();});
 }
 if path.as_ref().is_some_and(|p|s.library.plugins.contains(p))&&ui.button("Отключить").clicked(){remove=path.clone();}
 });
 });
 ui.label(RichText::new(&origin).small().color(DIM));
 if let Err(e)=manifest{ui.colored_label(Color32::LIGHT_RED,e);}
 });
 }
 });
 if let Some(path)=remove{match s.library.change(|lib|lib.plugins.retain(|p|p!=&path)){Ok(())=>panel.reload(&s.library),Err(e)=>panel.error=e}}
 });
 if panel.pending.is_some(){ui.horizontal(|ui|{ui.spinner();ui.label("Генерация кода…");});}
 }
 if !panel.status.is_empty(){ui.colored_label(MINT,&panel.status);}
 if !panel.error.is_empty(){ScrollArea::vertical().id_salt("plugin-error").max_height(93.).show(ui,|ui|{ui.colored_label(Color32::LIGHT_RED,&panel.error);});}
 });
        true
    }
}
impl Panel {
    fn reload(&mut self, lib: &Library) {
        self.status.clear();
        self.error.clear();
        self.entries = vec![(None, Ok(plugins::builtin()))];
        self.entries.extend(
            plugins::installed(lib)
                .iter()
                .map(|p| (Some(p.clone()), plugins::inspect(p))),
        );
    }
}
