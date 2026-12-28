use crate::{
    app::{Action, App},
    install::Row,
    pack::{Item, Pack, SITE, Selection},
    steam,
    words::{self, say},
};
use eframe::egui::{self, Color32 as Color, *};
use std::sync::atomic::Ordering;

pub const BG: Color = Color::from_rgb(236, 238, 242);
const INK: Color = Color::from_rgb(17, 17, 17);
const WHITE: Color = Color::WHITE;
const GREY: Color = Color::from_rgb(93, 100, 112);
const DIM: Color = Color::from_rgb(163, 168, 178);
const LINE: Color = Color::from_rgb(203, 207, 215);
const TINT: Color = Color::from_rgb(250, 241, 227);
const POTATO: Color = Color::from_rgb(222, 168, 98);
const PEEL: Color = Color::from_rgb(128, 78, 28);
const RED: Color = Color::from_rgb(190, 40, 60);
const ROSE: Color = Color::from_rgb(255, 140, 156);

const BAR: f32 = 52.;
const STRIP: f32 = 76.;
const FOOT: f32 = 66.;
const SIDE: f32 = 20.;
const ROW: f32 = 36.;
const HEAD: f32 = 34.;

#[derive(Clone, Copy)]
enum Face {
    Body,
    Small,
    Label,
    Name,
    Brand,
}
use Face::*;

impl Face {
    fn font(self) -> FontId {
        let (size, family) = match self {
            Body => (14.5, "regular"),
            Small => (13., "regular"),
            Label => (14., "semi"),
            Name => (15.5, "semi"),
            Brand => (20., "bold"),
        };
        FontId::new(size, FontFamily::Name(family.into()))
    }
}

pub fn fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    for (family, data) in [
        (
            "regular",
            include_bytes!("../assets/fonts/SairaSemiCondensed-Regular.ttf").as_slice(),
        ),
        (
            "semi",
            include_bytes!("../assets/fonts/SairaSemiCondensed-SemiBold.ttf").as_slice(),
        ),
        (
            "bold",
            include_bytes!("../assets/fonts/SairaSemiCondensed-Bold.ttf").as_slice(),
        ),
    ] {
        let mut chain = defs.families[&FontFamily::Proportional].clone();
        defs.font_data
            .insert(family.into(), FontData::from_static(data).into());
        chain.insert(0, family.into());
        defs.families.insert(FontFamily::Name(family.into()), chain);
    }
    ctx.set_fonts(defs);
    ctx.set_theme(Theme::Light);
    ctx.all_styles_mut(|s| {
        for style in [TextStyle::Body, TextStyle::Button] {
            s.text_styles.insert(style, Label.font());
        }
        s.spacing.button_padding = vec2(10., 6.);
        s.spacing.item_spacing.y = 0.;
        s.spacing.interact_size.y = 30.;
        let v = &mut s.visuals;
        v.window_fill = WHITE;
        v.panel_fill = WHITE;
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_stroke = Stroke::new(1_f32, INK);
        v.popup_shadow = Shadow::NONE;
        v.selection.bg_fill = POTATO;
        v.selection.stroke = Stroke::new(1_f32, INK);
        let w = &mut v.widgets;
        for (state, edge) in [
            (&mut w.noninteractive, LINE),
            (&mut w.inactive, LINE),
            (&mut w.hovered, INK),
            (&mut w.active, INK),
            (&mut w.open, INK),
        ] {
            state.corner_radius = CornerRadius::ZERO;
            state.bg_stroke = Stroke::new(1_f32, edge);
            state.fg_stroke = Stroke::new(1.5_f32, INK);
            state.bg_fill = WHITE;
            state.weak_bg_fill = WHITE;
            state.expansion = 0.;
        }
        w.hovered.weak_bg_fill = TINT;
        w.hovered.bg_fill = TINT;
    });
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

fn bytes(n: u64) -> String {
    let (v, u) = if n >= 1 << 20 {
        (n as f64 / 1048576., "MB")
    } else {
        (n as f64 / 1024., "KB")
    };
    let v = if v < 10. {
        format!("{v:.1}")
    } else {
        format!("{v:.0}")
    };
    format!("{} {u}", words::number(&v))
}

struct Canvas<'a> {
    ui: &'a mut Ui,
    p: Painter,
    next: u64,
    action: Option<Action>,
    active: bool,
}

impl Canvas<'_> {
    fn put(&self, x: f32, y: f32, side: Align2, s: &str, font: Face, color: Color) -> f32 {
        self.p
            .text(pos2(x.round(), y.round()), side, s, font.font(), color)
            .width()
    }
    fn text(&self, x: f32, y: f32, s: &str, font: Face, color: Color) -> f32 {
        self.put(x, y, Align2::LEFT_CENTER, s, font, color)
    }
    fn right(&self, x: f32, y: f32, s: &str, font: Face, color: Color) -> f32 {
        self.put(x, y, Align2::RIGHT_CENTER, s, font, color)
    }
    fn width(&self, s: &str, font: Face) -> f32 {
        self.p
            .layout_no_wrap(s.to_string(), font.font(), INK)
            .size()
            .x
    }
    fn clipped(&self, r: Rect, s: &str, font: Face, color: Color) -> f32 {
        let mut job = egui::text::LayoutJob::simple_singleline(s.into(), font.font(), color);
        job.wrap.max_width = r.width();
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = self.p.layout_job(job);
        let size = galley.size();
        self.p
            .galley(pos2(r.left(), r.center().y - size.y / 2.), galley, color);
        size.x
    }
    fn hover(&self, r: Rect) -> bool {
        self.active
            && self
                .ui
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|p| r.intersect(self.p.clip_rect()).contains(p))
    }
    fn clicked(&mut self, r: Rect) -> bool {
        self.next += 1;
        let r = r.intersect(self.p.clip_rect());
        self.active
            && r.is_positive()
            && self
                .ui
                .interact(r, Id::new(("control", self.next)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
    }
    fn link(&mut self, x: f32, y: f32, s: &str, font: Face, colors: [Color; 2]) -> (f32, bool) {
        let w = self.width(s, font);
        let r = rect(x - 6., y - 13., w + 12., 26.);
        let color = colors[usize::from(self.hover(r))];
        self.text(x, y, s, font, color);
        (w, self.clicked(r))
    }

    fn bar(&mut self, app: &App, w: f32) {
        self.p.rect_filled(rect(0., 0., w, BAR), 0, Color::BLACK);
        let y = BAR / 2.;
        let mut x = SIDE;
        x += self.text(x, y, "BATATALOCK", Brand, WHITE) + 34.;
        for (label, enabled, action) in [
            (
                say("Atualizar lista", "Refresh list", "Actualizar lista"),
                true,
                Action::Refresh,
            ),
            (
                say("Pasta de mods", "Mods folder", "Carpeta de mods"),
                app.cit.is_some(),
                Action::OpenFolder,
            ),
            (say("Registro", "Log", "Registro"), true, Action::Log),
            (
                say("Tirar do jogo", "Remove from game", "Quitar del juego"),
                app.can_remove,
                Action::Remove,
            ),
        ] {
            if enabled {
                let (tw, hit) = self.link(x, y, label, Label, [LINE, POTATO]);
                if hit {
                    self.action = Some(action);
                }
                x += tw + 24.;
            } else {
                x += self.text(x, y, label, Label, GREY) + 24.;
            }
        }
        let mut x = w - SIDE;
        for (lang, name) in [(2, "ES"), (1, "EN"), (0, "PT")] {
            let tw = self.width(name, Label);
            x -= tw;
            let on = words::current() == lang;
            let colors = if on { [WHITE; 2] } else { [DIM, WHITE] };
            if self.link(x, y, name, Label, colors).1 {
                words::choose(lang);
            }
            if on {
                self.p.rect_filled(rect(x, BAR - 4., tw, 4.), 0, POTATO);
            }
            x -= 20.;
        }
    }

    fn select<T: PartialEq + Clone>(
        &mut self,
        place: (usize, Rect),
        label: &str,
        shown: String,
        options: Vec<(T, String)>,
        current: Option<&T>,
    ) -> Option<T> {
        let (index, r) = place;
        self.text(r.left(), r.top() + 8., label, Small, GREY);
        let field = rect(r.left(), r.top() + 20., r.width(), 32.);
        let mut child = self.ui.new_child(UiBuilder::new().max_rect(field));
        if !self.active {
            child.disable();
        }
        let mut picked = None;
        ComboBox::from_id_salt(("select", index))
            .width(field.width())
            .height(330.)
            .selected_text(RichText::new(shown).font(Label.font()).color(INK))
            .show_ui(&mut child, |ui| {
                ui.set_min_width(field.width() - 12.);
                for (value, name) in options {
                    let on = current == Some(&value);
                    if ui.selectable_label(on, name).clicked() && !on {
                        picked = Some(value);
                    }
                }
            });
        picked
    }

    fn strip(&mut self, pack: &Pack, s: &Selection, w: f32) {
        let area = rect(0., BAR, w, STRIP);
        self.p.rect_filled(area, 0, WHITE);
        let gap = 12.;
        let each = (w - 2. * SIDE - 5. * gap) / 6.;
        let place = |i: usize| {
            (
                i,
                rect(SIDE + i as f32 * (each + gap), BAR + 10., each, 52.),
            )
        };
        let game = || say("Do jogo", "Game default", "Del juego").to_string();

        let now = s.preset();
        let names = [
            say("Padrão", "Standard", "Estándar"),
            say("Leve", "Light", "Ligero"),
            say("Batata", "Potato", "Patata"),
            say("Purê", "Mashed", "Puré"),
        ];
        let own = say("Meu", "Custom", "Propio");
        let list = names.iter().enumerate().map(|(i, n)| (i, n.to_string()));
        if let Some(i) = self.select(
            place(0),
            say("PERFIL", "PRESET", "PERFIL"),
            now.map_or(own, |i| names[i]).into(),
            list.collect(),
            now.as_ref(),
        ) {
            self.action = Some(Action::Preset(i));
        }

        let extreme = Item::extreme();
        let video = Item::video();
        let mut picks = vec![
            (
                1,
                say("TEXTURA", "TEXTURES", "TEXTURAS"),
                &extreme,
                s.extreme,
            ),
            (2, say("ESCALA", "RENDER SCALE", "ESCALA"), &video, s.video),
        ];
        for (index, id, label) in [
            (4, "particles", say("TIROS", "SHOTS", "DISPAROS")),
            (
                5,
                "hud",
                say("NÚMERO DE DANO", "DAMAGE NUMBERS", "NÚMEROS DE DAÑO"),
            ),
        ] {
            if let Some(i) = pack.option.iter().find(|i| i.id == id) {
                picks.push((index, label, i, s.enabled.contains(id)));
            } else if let Some(i) = pack.base.iter().find(|i| i.id == id) {
                picks.push((index, label, i, true));
            }
        }
        for (index, label, item, on) in picks {
            let chosen = s.chosen(item).filter(|_| on);
            let list = item
                .choice
                .iter()
                .map(|c| (c.id.clone(), words::item(c).title));
            let shown = chosen.map_or_else(game, |c| words::item(c).title);
            let id = chosen.map(|c| &c.id);
            if let Some(c) = self.select(place(index), label, shown, list.collect(), id) {
                self.action = Some(Action::Choose(item.id.clone(), c));
            }
        }
        if let Some(f) = pack.base.iter().find_map(|b| b.fov.as_ref()) {
            let value = s.fov.as_ref().unwrap_or(&f.default);
            let name = |v: &str| {
                if v == "0" { game() } else { words::number(v) }
            };
            let list = f.values().into_iter().map(|v| (v.clone(), name(&v)));
            if let Some(v) = self.select(
                place(3),
                say("CAMPO DE VISÃO", "FIELD OF VIEW", "CAMPO DE VISIÓN"),
                name(value),
                list.collect(),
                Some(value),
            ) {
                self.action = Some(Action::Fov((v != f.default).then_some(v)));
            }
        }
    }

    fn table(&mut self, app: &App, pack: &Pack, area: Rect, scroll: &mut f32) {
        let s = &app.selection;
        let own = [Item::extreme(), Item::video()];
        let mut items: Vec<_> = own
            .iter()
            .chain(&pack.option)
            .map(|i| (i, false))
            .chain(pack.base.iter().map(|i| (i, true)))
            .collect();
        items.sort_by_key(|(i, _)| words::order(i));

        let height = (HEAD + items.len() as f32 * ROW).min(area.height());
        let card = rect(area.left(), area.top(), area.width(), height);
        self.p.rect_filled(card, 0, WHITE);
        self.p
            .rect_filled(rect(card.left(), card.top(), card.width(), HEAD), 0, INK);
        let y = card.top() + HEAD / 2.;
        let (name, what, fps) = (card.left() + 46., card.left() + 232., card.right() - 16.);
        self.text(name, y, say("AJUSTE", "SETTING", "AJUSTE"), Small, WHITE);
        self.text(
            what,
            y,
            say("O QUE FAZ", "WHAT IT DOES", "QUÉ HACE"),
            Small,
            WHITE,
        );
        self.right(fps, y, "FPS", Small, WHITE);

        let body = Rect::from_min_max(pos2(card.left(), card.top() + HEAD), card.max);
        let full = items.len() as f32 * ROW;
        if self.hover(body) {
            *scroll -= self.ui.input(|i| i.smooth_scroll_delta.y);
        }
        *scroll = scroll.clamp(0., (full - body.height()).max(0.));
        let before = self.p.clone();
        self.p = self.p.with_clip_rect(body);
        let plan = if app.busy { None } else { app.plan.as_ref() };
        for (i, (item, fixed)) in items.into_iter().enumerate() {
            let top = body.top() + i as f32 * ROW - scroll.round();
            let r = rect(body.left(), top, body.width(), ROW);
            let y = r.center().y;
            let on = fixed
                || match item.id.as_str() {
                    "video" => s.video,
                    "extreme" => s.extreme,
                    _ => s.enabled.contains(&item.id) || s.included(item),
                };
            let fill = if !fixed && self.hover(r) {
                TINT
            } else if i % 2 == 1 {
                Color::from_rgb(246, 247, 249)
            } else {
                WHITE
            };
            self.p.rect_filled(r, 0, fill);

            let square = rect(r.left() + 16., y - 9., 18., 18.);
            if on {
                let (back, mark) = if fixed { (LINE, GREY) } else { (POTATO, INK) };
                self.p.rect_filled(square, 0, back);
                let at = |dx: f32, dy: f32| square.min + vec2(dx, dy);
                self.p.add(Shape::line(
                    vec![at(4., 9.5), at(7.5, 13.), at(14., 5.5)],
                    Stroke::new(2.2_f32, mark),
                ));
            } else {
                self.p
                    .rect_stroke(square, 0, Stroke::new(1.5_f32, DIM), StrokeKind::Inside);
            }

            let said = words::item(item);
            self.text(name, y, &said.title, Name, INK);
            let nums = s
                .chosen(item)
                .filter(|c| on && !fixed && c.stats())
                .unwrap_or(item);
            if !nums.avg.is_empty() {
                let v = words::number(&nums.avg.replace(".0%", "%"));
                self.right(fps, y, &v, Name, if on { INK } else { DIM });
            }
            let state = plan.and_then(|p| p.rows.get(&item.id));
            let mut end = fps - 62.;
            if matches!(state, Some(Row::Update)) {
                let label = say("Atualizar", "Update", "Actualizar");
                let x = end - self.width(label, Label);
                if self.link(x, y, label, Label, [PEEL, INK]).1 {
                    self.action = Some(Action::Update(item.id.clone()));
                }
                end = x - 16.;
            } else if fixed {
                let label = say("vem junto", "always on", "siempre incluido");
                end -= self.right(end, y, label, Small, DIM) + 16.;
            }
            let mut x = what;
            x += self.clipped(
                Rect::from_min_max(pos2(x, r.top()), pos2(end, r.bottom())),
                &said.text,
                Body,
                GREY,
            );
            let warning = words::warning(item);
            if !warning.is_empty() && x + 8. < end {
                self.clipped(
                    Rect::from_min_max(pos2(x + 8., r.top()), pos2(end, r.bottom())),
                    &warning,
                    Body,
                    RED,
                );
            }
            if !fixed && self.clicked(Rect::from_min_max(r.min, pos2(end, r.bottom()))) {
                self.action = Some(Action::Toggle(item.id.clone()));
            }
        }
        self.p = before;
        if full > body.height() {
            let thumb = body.height() * body.height() / full;
            let top = body.top() + (body.height() - thumb) * *scroll / (full - body.height());
            self.p
                .rect_filled(rect(body.right() - 5., top, 5., thumb), 0, DIM);
        }
    }

    fn foot(&mut self, app: &App, w: f32, h: f32) {
        let y = h - FOOT;
        self.p.rect_filled(rect(0., y, w, FOOT), 0, Color::BLACK);
        if app.busy && app.total > 0 {
            let done = app.progress.load(Ordering::Relaxed) as f32 / app.total as f32;
            self.p
                .rect_filled(rect(0., y, w * done.min(1.), 4.), 0, POTATO);
        }
        let (mut text, mut color, label, can) = status(app);
        if let Some(error) = &app.check_error {
            text = error.clone();
            color = ROSE;
        } else if let Some((s, error)) = &app.note {
            text = s.clone();
            color = if *error { ROSE } else { WHITE };
        } else if !app.busy
            && let Some(warning) = &app.feed_warning
        {
            text = warning.clone();
            color = ROSE;
        }
        let bw = (self.width(label, Name) + 44.).max(150.);
        let button = rect(w - SIDE - bw, y + 14., bw, 38.);
        let line = rect(SIDE, y + 11., button.left() - SIDE - 20., 22.);
        self.clipped(line, &text, Name, color);
        if self.width(&text, Name) > line.width() {
            self.ui
                .interact(line, Id::new("status"), Sense::hover())
                .on_hover_text(text);
        }

        let y = y + 46.;
        let path = match &app.cit {
            Some(cit) => steam::display_path(cit),
            None => words::missing().into(),
        };
        let change = say("Trocar pasta", "Change folder", "Cambiar carpeta");
        let free = line.width() - self.width(change, Small) - 14.;
        let x = SIDE + self.clipped(rect(SIDE, y - 9., free, 18.), &path, Small, DIM) + 14.;
        let (cw, hit) = self.link(x, y, change, Small, [POTATO, WHITE]);
        if hit {
            self.action = Some(Action::Folder);
        }
        let credit = say(
            "Mods e medição de FPS: jcStani e HoppCX",
            "Mods and FPS figures: jcStani and HoppCX",
            "Mods y medición de FPS: jcStani y HoppCX",
        );
        let x = button.left() - 20. - self.width(credit, Small);
        if x > SIDE + cw + 14. + self.width(&path, Small) + 30.
            && self.link(x, y, credit, Small, [DIM, WHITE]).1
        {
            self.ui.ctx().open_url(OpenUrl::new_tab(SITE));
        }

        let (fill, ink) = match (can, self.hover(button)) {
            (true, false) => (POTATO, Color::BLACK),
            (true, true) => (WHITE, Color::BLACK),
            _ => (Color::from_rgb(44, 46, 52), DIM),
        };
        self.p.rect_filled(button, 5, fill);
        self.p.text(
            button.center(),
            Align2::CENTER_CENTER,
            label,
            Name.font(),
            ink,
        );
        if can && self.clicked(button) {
            self.action = Some(Action::Main);
        }
    }
}

fn status(app: &App) -> (String, Color, &'static str, bool) {
    let wait = say("Aguarde", "Wait", "Espera");
    let again = say("Tentar de novo", "Try again", "Reintentar");
    let install = say("Instalar", "Install", "Instalar");
    if app.busy {
        let text = if app.total > 0 {
            let done = bytes(app.progress.load(Ordering::Relaxed));
            let verb = say("Baixando", "Downloading", "Descargando");
            format!("{verb} {done} / {}", bytes(app.total))
        } else {
            say(
                "Gravando os arquivos",
                "Writing files",
                "Guardando los archivos",
            )
            .into()
        };
        return (text, WHITE, wait, false);
    }
    if app.loading {
        let text = say("Baixando a lista", "Loading the list", "Cargando la lista");
        return (text.into(), DIM, wait, false);
    }
    if app.pack.is_none() {
        return (words::no_pack().into(), ROSE, again, true);
    }
    if app.cit.is_none() {
        let label = say("Escolher pasta", "Choose folder", "Elegir carpeta");
        return (words::missing().into(), ROSE, label, true);
    }
    let Some(p) = &app.plan else {
        return if app.check_error.is_some() {
            (String::new(), ROSE, again, true)
        } else {
            let text = say(
                "Lendo a pasta do jogo",
                "Reading the game folder",
                "Leyendo la carpeta del juego",
            );
            (text.into(), DIM, wait, false)
        };
    };
    if p.current() {
        let text = say("Instalado", "Installed", "Instalado");
        return (text.into(), WHITE, install, false);
    }
    let (text, label) = if !p.installed {
        (
            say("Não instalado", "Not installed", "No instalado"),
            install,
        )
    } else if p.pending {
        (
            say(
                "Mudanças não salvas",
                "Unsaved changes",
                "Cambios sin guardar",
            ),
            say("Salvar", "Save", "Guardar"),
        )
    } else {
        (
            say("Tem versão nova", "New version", "Hay versión nueva"),
            say("Atualizar", "Update", "Actualizar"),
        )
    };
    let text = if p.bytes > 0 {
        format!("{text} · {}", bytes(p.bytes))
    } else {
        text.into()
    };
    (text, WHITE, label, true)
}

pub fn draw(ui: &mut Ui, app: &mut App) {
    let (w, h) = (ui.max_rect().width(), ui.max_rect().height());
    let p = ui.painter().clone();
    let mut c = Canvas {
        ui,
        p,
        next: 0,
        action: None,
        active: !app.busy && !app.loading && !app.confirming_removal,
    };
    c.bar(app, w);
    if let Some(pack) = app.pack.clone() {
        c.strip(&pack, &app.selection, w);
        let top = BAR + STRIP + 14.;
        let area = rect(SIDE, top, w - 2. * SIDE, h - FOOT - 14. - top);
        let mut scroll = app.scroll;
        c.table(app, &pack, area, &mut scroll);
        app.scroll = scroll;
    }
    c.foot(app, w, h);

    let action = c.action.take();
    if app.confirming_removal {
        let modal = Modal::new(Id::new("confirm_removal"))
            .frame(Frame::new().fill(WHITE).inner_margin(24))
            .show(ui.ctx(), |ui| {
                ui.set_width(340.);
                let line = |s: &str, f: Face| RichText::new(s).font(f.font()).color(INK);
                ui.label(line(words::remove().0, Name));
                ui.add_space(6.);
                ui.label(line(words::remove().1, Body));
                ui.add_space(18.);
                ui.horizontal(|ui| {
                    let yes = ui.button(say("Tirar", "Remove", "Quitar")).clicked();
                    if ui.button(say("Cancelar", "Cancel", "Cancelar")).clicked() {
                        ui.close();
                    }
                    yes
                })
                .inner
            });
        if modal.inner || modal.should_close() {
            app.finish_removal_dialog(ui.ctx(), modal.inner);
        }
    } else if let Some(action) = action {
        app.action(ui.ctx(), action);
    }
}
