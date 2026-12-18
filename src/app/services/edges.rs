use super::*;
fn route(a: Rect, b: Rect, logical: bool, z: f32) -> [Pos2; 4] {
    let (start, end, mid) = if a.right() < b.left() {
        (
            a.right_center(),
            b.left_center(),
            (a.right() + b.left()) / 2.,
        )
    } else if b.right() < a.left() {
        (
            a.left_center(),
            b.right_center(),
            (b.right() + a.left()) / 2.,
        )
    } else {
        (
            a.right_center(),
            b.right_center(),
            a.right().max(b.right()) + 11. * z,
        )
    };
    let mid = if logical {
        mid + (end.x - start.x) * 0.12
    } else {
        mid
    };
    [start, pos2(mid, start.y), pos2(mid, end.y), end]
}
fn paint(p: &Painter, path: [Pos2; 4], logical: bool, hover: bool) {
    let [start, _, bend, end] = path;
    let mid = bend.x;
    let color = if hover {
        MINT
    } else if logical {
        GOLD
    } else {
        BLUE
    };
    let stroke = Stroke::new(
        if hover {
            3.
        } else if logical {
            1.8
        } else {
            1.
        },
        color,
    );
    if logical {
        // Clip before tessellation so distant services cannot allocate off-screen dashes.
        let clip = p.clip_rect().expand(4.);
        for pair in path.windows(2) {
            if clip.intersects(Rect::from_two_pos(pair[0], pair[1])) {
                let segment = [clip.clamp(pair[0]), clip.clamp(pair[1])];
                if segment[0] != segment[1] {
                    p.extend(Shape::dashed_line(&segment, stroke, 6., 4.))
                }
            }
        }
    } else {
        p.add(Shape::line(path.to_vec(), stroke));
    }
    p.circle_filled(start, 3., color);
    let d = (mid - end.x).signum() * 6.;
    p.add(Shape::convex_polygon(
        vec![end, end + vec2(d, -4.), end + vec2(d, 4.)],
        color,
        Stroke::NONE,
    ));
}

#[derive(Clone, Copy)]
struct EdgeKey {
    service: Option<u64>,
    index: usize,
}
impl EdgeKey {
    fn relation(self, p: &Project) -> Relation {
        if let Some(id) = self.service {
            let m = &p.services.iter().find(|s| s.id == id).unwrap().schema;
            let l = &m.links[self.index];
            Relation {
                from: Field::new(id, &m.tables[l.from], l.col),
                to: Field::new(id, &m.tables[l.to], l.target),
            }
        } else {
            p.links[self.index].clone()
        }
    }
}

#[derive(Default)]
pub(super) struct Paths(Vec<(EdgeKey, [Pos2; 4])>);
impl Paths {
    pub(super) fn add(&mut self, service: Option<u64>, index: usize, a: Rect, b: Rect, z: f32) {
        self.0.push((
            EdgeKey { service, index },
            route(a, b, service.is_none(), z),
        ));
    }
    fn hits(&self, pos: Pos2) -> Vec<usize> {
        let mut best = 7.;
        let mut hits = vec![];
        for (i, (_, path)) in self.0.iter().enumerate() {
            // Orthogonal segments, including gaps in dashed strokes. Keep tolerance in screen points.
            let distance = path
                .windows(2)
                .map(|v| Rect::from_two_pos(v[0], v[1]).clamp(pos).distance(pos))
                .fold(f32::INFINITY, f32::min);
            if distance > 7. {
                continue;
            }
            if distance < best - 0.5 {
                hits.clear()
            }
            if distance <= best + 0.5 {
                hits.push(i);
                best = best.min(distance)
            }
        }
        hits
    }
    pub(super) fn draw(self, ui: &Ui, w: &mut Workspace) {
        let pointer = ui.ctx().pointer_hover_pos().filter(|_| {
            ui.ui_contains_pointer()
                && w.drag.is_none()
                && w.editor.is_none()
                && w.picker.is_none()
                && w.confirm.is_none()
                && !ui.input(|i| i.pointer.is_decidedly_dragging())
        });
        let hits = pointer.map(|pos| self.hits(pos)).unwrap_or_default();
        for (i, (key, path)) in self.0.iter().enumerate() {
            if hits.binary_search(&i).is_err() {
                paint(ui.painter(), *path, key.service.is_none(), false)
            }
        }
        for &i in &hits {
            let (key, path) = self.0[i];
            paint(ui.painter(), path, key.service.is_none(), true)
        }
        if let Some(&first) = hits.first() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if ui.input(|i| i.pointer.primary_clicked()) {
                let key = self.0[first].0;
                let candidates = hits.into_iter().map(|i| self.0[i].0).collect();
                w.editor = Some(Editor {
                    key,
                    draft: key.relation(&w.project),
                    candidates,
                    delete: false,
                });
            }
        }
    }
}
pub(super) struct Editor {
    key: EdgeKey,
    draft: Relation,
    candidates: Vec<EdgeKey>,
    delete: bool,
}

fn resolve(m: &Model, f: &Field) -> Option<(usize, usize)> {
    let t = m
        .tables
        .iter()
        .position(|t| t.name == f.table && t.schema == f.schema)?;
    let c = m.tables[t]
        .columns
        .iter()
        .position(|c| c.name == f.column)?;
    Some((t, c))
}

impl Editor {
    pub(super) fn logical(index: usize, draft: Relation) -> Self {
        Self {
            key: EdgeKey {
                service: None,
                index,
            },
            draft,
            candidates: vec![],
            delete: false,
        }
    }
    fn issue(&self, p: &Project) -> Option<&'static str> {
        let r = &self.draft;
        for f in [&r.from, &r.to] {
            if !p
                .services
                .iter()
                .any(|s| s.id == f.service && s.contains(f))
            {
                return Some("Выберите существующую таблицу и поле.");
            }
        }
        if let Some(id) = self.key.service {
            if r.from.service != id || r.to.service != id || r.from == r.to {
                return Some("Выберите разные поля этого сервиса.");
            }
            let m = &p.services.iter().find(|s| s.id == id)?.schema;
            let (from, col) = resolve(m, &r.from)?;
            let (to, target) = resolve(m, &r.to)?;
            if m.links.iter().enumerate().any(|(i, l)| {
                i != self.key.index && (l.from, l.col, l.to, l.target) == (from, col, to, target)
            }) {
                return Some("Такая связь уже есть.");
            }
        } else {
            if r.from.service == r.to.service {
                return Some("Выберите два разных сервиса.");
            }
            if p.links
                .iter()
                .enumerate()
                .any(|(i, l)| i != self.key.index && (l == r || l.from == r.to && l.to == r.from))
            {
                return Some("Эти поля уже связаны.");
            }
        }
        None
    }
    fn apply(self, p: &mut Project) {
        let i = self.key.index;
        if let Some(id) = self.key.service {
            let m = &mut p.services.iter_mut().find(|s| s.id == id).unwrap().schema;
            let (old_t, old_c) = (m.links[i].from, m.links[i].col);
            if self.delete {
                m.links.remove(i);
            } else {
                let (from, col) = resolve(m, &self.draft.from).unwrap();
                let (to, target) = resolve(m, &self.draft.to).unwrap();
                let l = &mut m.links[i];
                (l.from, l.col, l.to, l.target) = (from, col, to, target);
                m.tables[from].columns[col].fk = true;
            }
            m.tables[old_t].columns[old_c].fk =
                m.links.iter().any(|l| l.from == old_t && l.col == old_c);
        } else if self.delete {
            p.links.remove(i);
        } else {
            p.links[i] = self.draft;
        }
    }
}

fn endpoint(ui: &mut Ui, services: &[Service], f: &mut Field, logical: bool) {
    let service = services.iter().find(|s| s.id == f.service).unwrap();
    let mut change = None;
    if logical {
        ComboBox::from_id_salt("service")
            .width(253.)
            .selected_text(short(&service.name, 24))
            .show_ui(ui, |ui| {
                for s in services {
                    if ui.selectable_label(s.id == f.service, &s.name).clicked() {
                        change = Some(s)
                    }
                }
            });
    } else {
        ui.colored_label(COLORS[service.color], &service.name);
    }
    let s = change.unwrap_or(service);
    if change.is_some() {
        *f = Field {
            service: s.id,
            schema: String::new(),
            table: String::new(),
            column: String::new(),
        };
    }
    let tables = &s.schema.tables;
    let mut table = tables
        .iter()
        .find(|t| t.schema == f.schema && t.name == f.table);
    ComboBox::from_id_salt("table")
        .width(253.)
        .selected_text(if f.table.is_empty() {
            "Выберите таблицу".into()
        } else {
            short(&format!("{}.{}", f.schema, f.table), 26)
        })
        .show_ui(ui, |ui| {
            for t in tables {
                if ui
                    .selectable_label(t.name == f.table && t.schema == f.schema, t.label())
                    .clicked()
                {
                    if t.name != f.table || t.schema != f.schema {
                        f.column.clear()
                    }
                    f.schema = t.schema.clone();
                    f.table = t.name.clone();
                    table = Some(t);
                }
            }
        });
    ComboBox::from_id_salt("column")
        .width(253.)
        .selected_text(if f.column.is_empty() {
            "Выберите поле".into()
        } else {
            short(&f.column, 26)
        })
        .show_ui(ui, |ui| {
            if let Some(t) = table {
                for c in &t.columns {
                    ui.selectable_value(
                        &mut f.column,
                        c.name.clone(),
                        format!("{}   ·   {}", c.name, c.ty),
                    );
                }
            }
        });
    if let Some(c) = table.and_then(|t| t.columns.iter().find(|c| c.name == f.column)) {
        ui.colored_label(DIM, &c.ty);
    } else {
        ui.colored_label(GOLD, "Поле не выбрано или удалено");
    }
}

impl Workspace {
    pub(super) fn edit_relation(&mut self, ctx: &Context) {
        let Some(mut e) = self.editor.take() else {
            return;
        };
        let mut cancel = false;
        let mut save = false;
        Modal::new(Id::new("map-edge-edit")).show(ctx, |ui| {
            ui.set_width(580.);
            ui.horizontal(|ui| {
                ui.heading("Изменить связь");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button("×").clicked();
                });
            });
            if e.candidates.len() > 1 {
                ComboBox::from_id_salt("overlap")
                    .width(570.)
                    .selected_text(format!(
                        "В этой точке связей: {}   ·   Выбрать другую",
                        e.candidates.len()
                    ))
                    .show_ui(ui, |ui| {
                        for key in &e.candidates {
                            let r = key.relation(&self.project);
                            let name = |f: &Field| {
                                self.project
                                    .services
                                    .iter()
                                    .find(|s| s.id == f.service)
                                    .unwrap()
                                    .name
                                    .as_str()
                            };
                            if ui
                                .selectable_label(
                                    key.index == e.key.index && key.service == e.key.service,
                                    format!(
                                        "{} / {}   —   {} / {}",
                                        name(&r.from),
                                        r.from.label(),
                                        name(&r.to),
                                        r.to.label()
                                    ),
                                )
                                .clicked()
                            {
                                e.key = *key;
                                e.draft = r;
                                e.delete = false;
                            }
                        }
                    });
            }
            let logical = e.key.service.is_none();
            if logical {
                ui.colored_label(GOLD, "Межсервисная связь");
            } else {
                ui.colored_label(BLUE, "Внешний ключ · только в снимке карты");
                ui.label("При обновлении сервиса его связи загрузятся заново из источника.");
            }
            ui.separator();
            ui.columns(2, |cols| {
                for (i, (label, f)) in [("Откуда", &mut e.draft.from), ("Куда", &mut e.draft.to)]
                    .into_iter()
                    .enumerate()
                {
                    cols[i].push_id(i, |ui| {
                        ui.strong(label);
                        endpoint(ui, &self.project.services, f, logical);
                    });
                }
            });
            if ui.button("Поменять направление").clicked() {
                std::mem::swap(&mut e.draft.from, &mut e.draft.to)
            }
            ui.separator();
            let issue = e.issue(&self.project);
            if e.delete {
                ui.colored_label(GOLD, "Удалить эту связь с карты?");
            } else if let Some(msg) = issue {
                ui.colored_label(GOLD, msg);
            }
            ui.horizontal(|ui| {
                if ui
                    .button(
                        RichText::new(if e.delete {
                            "Подтвердить удаление"
                        } else {
                            "Удалить связь"
                        })
                        .color(COLORS[4]),
                    )
                    .clicked()
                {
                    if e.delete {
                        save = true
                    } else {
                        e.delete = true
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !e.delete
                        && ui
                            .add_enabled(issue.is_none(), action("Сохранить"))
                            .clicked()
                    {
                        save = true
                    }
                    if ui.button("Отмена").clicked()
                        || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                    {
                        if e.delete {
                            e.delete = false
                        } else {
                            cancel = true
                        }
                    }
                });
            });
        });
        if save {
            e.apply(&mut self.project);
            self.dirty = true;
            self.suggestions = None;
            self.message.clear()
        } else if !cancel {
            self.editor = Some(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hit_paths_at_multiple_scales() {
        for z in [0.25, 1., 2.5] {
            let mut paths = Paths::default();
            let a = Rect::from_min_size(pos2(0., 0.), vec2(280., 30.) * z);
            let b = Rect::from_min_size(pos2(460. * z, 140. * z), a.size());
            paths.add(None, 0, a, b, z);
            let r = paths.0[0].1;
            assert_eq!(paths.hits(r[3] + vec2(-3., 3.)), [0]);
            assert_eq!(paths.hits(r[1].lerp(r[2], 0.5) + vec2(5., 0.)), [0]);
            assert!(paths.hits(r[1].lerp(r[2], 0.5) + vec2(12., 0.)).is_empty());
            paths.add(None, 1, a, b, z);
            assert_eq!(paths.hits(r[3]), [0, 1]);
        }
    }
    #[test]
    fn logical_edit_and_duplicate() {
        let mut p = Project::example();
        let mut e = Editor::logical(0, p.links[0].clone());
        e.draft = p.links[1].clone();
        assert!(e.issue(&p).is_some());
        e.draft = p.links[0].clone();
        std::mem::swap(&mut e.draft.from, &mut e.draft.to);
        assert!(e.issue(&p).is_none());
        let expected = e.draft.from.clone();
        e.apply(&mut p);
        assert_eq!(p.links[0].from, expected);
        p.validate().unwrap();
    }
    #[test]
    fn snapshot_edit_updates_flags() {
        let mut p = Project::example();
        let key = EdgeKey {
            service: Some(p.services[1].id),
            index: 0,
        };
        let mut e = Editor {
            key,
            draft: key.relation(&p),
            delete: false,
            candidates: vec![],
        };
        std::mem::swap(&mut e.draft.from, &mut e.draft.to);
        assert!(e.issue(&p).is_none());
        e.apply(&mut p);
        let m = &p.services[1].schema;
        assert!(!m.tables[1].columns[1].fk);
        assert!(m.tables[0].columns[0].fk);
        Editor {
            key,
            draft: key.relation(&p),
            delete: true,
            candidates: vec![],
        }
        .apply(&mut p);
        assert!(!p.services[1].schema.tables[0].columns[0].fk);
        p.validate().unwrap();
    }
}
