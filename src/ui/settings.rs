use std::path::{Path, PathBuf};

use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tab::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{CategoriesView, PaymentMethodsView, card, card_title, field};
use crate::import::API_KEY_ENV;
use crate::model::Month;
use crate::state::AppState;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Categories,
    PaymentMethods,
    Import,
    Data,
    Appearance,
}

impl Section {
    const ALL: [Section; 5] = [
        Section::Categories,
        Section::PaymentMethods,
        Section::Import,
        Section::Data,
        Section::Appearance,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Categories => "Categories",
            Section::PaymentMethods => "Payment methods",
            Section::Import => "Import",
            Section::Data => "Data",
            Section::Appearance => "Appearance",
        }
    }
}

/// Everything that configures the app rather than recording money, one tab
/// per section. Add new sections to [`Section`].
pub struct SettingsView {
    state: Entity<AppState>,
    section: Section,
    categories: Entity<CategoriesView>,
    payment_methods: Entity<PaymentMethodsView>,
    api_key: Entity<InputState>,
    /// Confirms the last save of the API key.
    api_key_notice: Option<SharedString>,
    /// The result of the last export, backup or restore; `true` if it failed.
    data_notice: Option<(bool, SharedString)>,
}

impl SettingsView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            categories: cx.new(|cx| CategoriesView::new(state.clone(), window, cx)),
            payment_methods: cx.new(|cx| PaymentMethodsView::new(state.clone(), window, cx)),
            api_key: cx.new(|cx| {
                let mut input = InputState::new(window, cx)
                    .placeholder("sk-ant-…")
                    .masked(true);
                if let Some(key) = state.read(cx).saved_api_key() {
                    input.set_value(key, window, cx);
                }
                input
            }),
            api_key_notice: None,
            data_notice: None,
            state,
            section: Section::Categories,
        }
    }

    fn save_api_key(&mut self, cx: &mut Context<Self>) {
        let key = self.api_key.read(cx).value().trim().to_string();
        self.state.update(cx, |s, cx| s.set_api_key(&key, cx));
        self.api_key_notice = Some(if key.is_empty() {
            "API key removed.".into()
        } else {
            "API key saved.".into()
        });
        cx.notify();
    }

    fn set_data_notice(
        &mut self,
        failed: bool,
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.data_notice = Some((failed, text.into()));
        cx.notify();
    }

    /// Ask where to save a file, then run `save` with the chosen path.
    fn save_as(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        save: impl FnOnce(&mut Self, &Path, &mut Context<Self>) + 'static,
    ) {
        let dir = self.start_dir(cx);
        let path = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = path.await {
                this.update(cx, |this, cx| save(this, &path, cx)).ok();
            }
        })
        .detach();
    }

    /// Where file prompts open: the home folder, else the database's folder.
    fn start_dir(&self, cx: &App) -> PathBuf {
        directories::BaseDirs::new()
            .map(|d| d.home_dir().to_path_buf())
            .or_else(|| {
                self.state
                    .read(cx)
                    .db_path()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
            })
            .unwrap_or_default()
    }

    fn export_csv(&mut self, month: Option<Month>, window: &mut Window, cx: &mut Context<Self>) {
        let name = match month {
            Some(m) => format!("transactions-{}.csv", m.key()),
            None => "transactions.csv".to_string(),
        };
        self.save_as(name, window, cx, move |this, path, cx| {
            let result = this.state.update(cx, |s, _| s.export_csv(month, path));
            match result {
                Ok(n) => {
                    let s = if n == 1 { "" } else { "s" };
                    this.set_data_notice(false, format!("Exported {n} transaction{s}."), cx);
                }
                Err(e) => this.set_data_notice(true, format!("Export failed: {e:#}"), cx),
            }
        });
    }

    fn back_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!(
            "budget-{}.db",
            chrono::Local::now().date_naive().format("%Y-%m-%d")
        );
        self.save_as(name, window, cx, |this, path, cx| {
            let result = this.state.update(cx, |s, _| s.backup_to(path));
            match result {
                Ok(()) => this.set_data_notice(false, "Backup saved.", cx),
                Err(e) => this.set_data_notice(true, format!("Backup failed: {e:#}"), cx),
            }
        });
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Restore".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| {
                    let result = this.state.update(cx, |s, cx| s.restore_from(&path, cx));
                    match result {
                        Ok(()) => this.set_data_notice(
                            false,
                            "Restored. Your previous data was kept as a .before-restore file \
                             next to the database.",
                            cx,
                        ),
                        Err(e) => this.set_data_notice(true, format!("Restore failed: {e:#}"), cx),
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    fn render_data(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let month = self.state.read(cx).month;
        let db_path = self.state.read(cx).db_path();
        card(cx)
            .m_6()
            .p_4()
            .gap_3()
            .max_w(px(560.))
            .child(card_title("Export"))
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("Save transactions as a CSV file for a spreadsheet."),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("export-month")
                            .label(format!("Export {} (CSV)…", month.label()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.export_csv(Some(month), window, cx)
                            })),
                    )
                    .child(
                        Button::new("export-all")
                            .label("Export all time (CSV)…")
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.export_csv(None, window, cx)
                                }),
                            ),
                    ),
            )
            .child(card_title("Backup"))
            .child(div().text_sm().text_color(muted).child(
                "Restoring replaces all current data with the backup. The current data \
                 is kept next to the database as a .before-restore file.",
            ))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("back-up")
                            .label("Back up database…")
                            .on_click(cx.listener(|this, _, window, cx| this.back_up(window, cx))),
                    )
                    .child(
                        Button::new("restore")
                            .label("Restore from backup…")
                            .on_click(cx.listener(|this, _, window, cx| this.restore(window, cx))),
                    ),
            )
            .children(self.data_notice.clone().map(|(failed, notice)| {
                let color = if failed {
                    cx.theme().danger
                } else {
                    cx.theme().success
                };
                div().text_sm().text_color(color).child(notice)
            }))
            .child(card_title("Database file"))
            .children(db_path.map(|path| {
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(muted)
                            .child(path.display().to_string()),
                    )
                    .child(
                        Button::new("reveal-db")
                            .label("Reveal in Finder")
                            .on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path))),
                    )
            }))
    }

    fn render_import(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let env_note = (self.state.read(cx).saved_api_key().is_none()
            && std::env::var(API_KEY_ENV).is_ok_and(|k| !k.trim().is_empty()))
        .then(|| format!("Using the key from the {API_KEY_ENV} environment variable."));
        card(cx)
            .m_6()
            .p_4()
            .gap_3()
            .max_w(px(560.))
            .child(card_title("Anthropic API key"))
            .child(div().text_sm().text_color(muted).child(
                "Importing reads screenshots of transactions with Claude, so each \
                 screenshot is sent to Anthropic's API. Create a key at \
                 console.anthropic.com. It is saved in this app's database on this computer.",
            ))
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    .child(field("API key", Input::new(&self.api_key).mask_toggle(), cx).flex_1())
                    .child(
                        Button::new("save-api-key")
                            .primary()
                            .label("Save")
                            .on_click(cx.listener(|this, _, _, cx| this.save_api_key(cx))),
                    ),
            )
            .children(env_note.map(|note| div().text_sm().text_color(muted).child(note)))
            .children(
                self.api_key_notice
                    .clone()
                    .map(|notice| div().text_sm().text_color(cx.theme().success).child(notice)),
            )
    }

    fn render_appearance(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        let option = |mode: ThemeMode, label: &'static str| {
            Button::new(label)
                .label(label)
                .map(|b| {
                    if mode.is_dark() == dark {
                        b.secondary()
                    } else {
                        b.ghost()
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.state.update(cx, |s, cx| s.set_theme_mode(mode, cx));
                }))
        };
        card(cx)
            .m_6()
            .p_4()
            .gap_3()
            .max_w(px(560.))
            .child(card_title("Theme"))
            .child(
                h_flex()
                    .gap_1()
                    .child(option(ThemeMode::Light, "Light"))
                    .child(option(ThemeMode::Dark, "Dark")),
            )
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = Section::ALL
            .iter()
            .position(|s| *s == self.section)
            .unwrap_or(0);
        let view = cx.entity().downgrade();
        let tabs = TabBar::new("settings-tabs")
            .underline()
            .px_6()
            .selected_index(selected)
            .children(Section::ALL.map(|s| s.label()))
            .on_click(move |ix, _, cx| {
                if let Some(section) = Section::ALL.get(*ix).copied() {
                    view.update(cx, |this, cx| {
                        this.section = section;
                        cx.notify();
                    })
                    .ok();
                }
            });

        let body = match self.section {
            Section::Categories => self.categories.clone().into_any_element(),
            Section::PaymentMethods => self.payment_methods.clone().into_any_element(),
            Section::Import => self.render_import(cx).into_any_element(),
            Section::Data => self.render_data(cx).into_any_element(),
            Section::Appearance => self.render_appearance(cx).into_any_element(),
        };

        v_flex()
            .size_full()
            .child(tabs)
            .child(div().flex_1().min_h_0().child(body))
    }
}
