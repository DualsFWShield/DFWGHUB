//! Onglet « Mises à jour » : version installée, dépôt GitHub des releases,
//! recherche et installation de la dernière version sans quitter DFWGHub.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _, SharedString, Styled as _,
    Window, div, px,
};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};

use super::theme::{self, Typography as _};
use super::widgets::{
    self, Tone, callout, control_button, control_input, icon, kv_row, muted, panel, progress_bar,
};
use super::GHubApp;
use crate::update::{self, UpdateStatus};

fn human_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} Mo", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.0} Ko", bytes as f64 / 1024.0)
    }
}

impl GHubApp {
    /// Enregistre le dépôt saisi s'il est valide et différent de la configuration.
    /// Renvoie vrai si la configuration a changé ; erreur si le format est invalide.
    fn persist_update_repo(&mut self) -> Result<bool, String> {
        let raw = self.update_repo_edit.trim().to_string();
        if raw.is_empty() {
            self.update_repo_edit.clear();
            if self.config.update_repo.take().is_some() {
                self.commit();
                return Ok(true);
            }
            return Ok(false);
        }
        match update::normalize_repo(&raw) {
            Some(repo) => {
                let changed = self.config.update_repo.as_deref() != Some(repo.as_str());
                self.update_repo_edit = repo.clone();
                if changed {
                    self.config.update_repo = Some(repo);
                    self.commit();
                }
                Ok(changed)
            }
            None => Err(format!(
                "Dépôt invalide : « {raw} ». Format attendu : propriétaire/dépôt (exemple : noah/DFWGHub)."
            )),
        }
    }

    /// Bouton « Enregistrer » du dépôt (ou touche Entrée dans le champ).
    pub(super) fn save_update_repo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.persist_update_repo() {
            Ok(changed) => {
                let value = self.update_repo_edit.clone();
                self.set_input_if_changed("update_repo", value, "propriétaire/dépôt", window, cx);
                self.notice = None;
                if changed {
                    update::check_async(self.config.update_repo.as_deref());
                }
            }
            Err(message) => self.notice = Some(message),
        }
        self.update_status = update::status();
        cx.notify();
    }

    /// Bouton « Rechercher une mise à jour » : enregistre d'abord le dépôt saisi.
    pub(super) fn check_updates(&mut self, cx: &mut Context<Self>) {
        match self.persist_update_repo() {
            Ok(_) => {
                self.notice = None;
                update::check_async(self.config.update_repo.as_deref());
            }
            Err(message) => self.notice = Some(message),
        }
        self.update_status = update::status();
        cx.notify();
    }

    /// Bouton « Installer » : téléchargement puis remplacement sur place.
    pub(super) fn install_update(&mut self, cx: &mut Context<Self>) {
        update::install_async();
        self.update_status = update::status();
        cx.notify();
    }

    pub(super) fn updates_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = theme::palette(cx);
        let status = self.update_status.clone();
        let busy = update::is_busy();
        let repo_input = self.input(
            "update_repo",
            self.update_repo_edit.clone(),
            "propriétaire/dépôt",
            window,
            cx,
        );
        let repo_effective = update::resolve_repo(self.config.update_repo.as_deref());

        let header = h_flex()
            .flex_shrink_0()
            .w_full()
            .items_baseline()
            .gap_3()
            .child(self.view_title("Mises à jour", pal))
            .child(muted(
                format!(
                    "DFWGHub {} — mises à jour intégrées via GitHub Releases",
                    update::version_label()
                ),
                pal,
            ));

        // ---------- Version installée ----------
        let exe_path = std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "—".to_string());
        let version_content = v_flex()
            .w_full()
            .gap_2()
            .child(kv_row(
                pal,
                "Version",
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(update::version_label()),
            ))
            .child(kv_row(
                pal,
                "Exécutable",
                div()
                    .font_family(widgets::MONO)
                    .text_caption()
                    .child(exe_path),
            ))
            .child(kv_row(
                pal,
                "Dépôt interrogé",
                div()
                    .font_family(widgets::MONO)
                    .text_caption()
                    .child(repo_effective.clone().unwrap_or_else(|| "non configuré".to_string())),
            ));
        let mut version_panel = panel(pal, "Version installée", "info", version_content);
        if update::BUILD_ID.is_empty() {
            version_panel = version_panel.child(callout(
                cx,
                Tone::Info,
                "Build local (compilé hors CI) : seule la version est comparée à l'étiquette de la release. Les builds publiés par la CI portent un identifiant « 0.1.0-build.N » qui permet de détecter chaque nouvelle publication.",
            ));
        }

        // ---------- Dépôt GitHub ----------
        let repo_dirty = self.update_repo_edit.trim()
            != self.config.update_repo.as_deref().unwrap_or("");
        let repo_content = v_flex()
            .w_full()
            .gap_2()
            .child(
                div()
                    .text_body()
                    .text_color(pal.text_primary)
                    .child("Dépôt GitHub qui publie les releases de DFWGHub (installateur et exécutable portable). L'application interroge sa dernière release ; « Installer » télécharge l'exécutable portable et remplace la version en cours."),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(200.))
                            .child(control_input(&repo_input)),
                    )
                    .child(
                        control_button("update-repo-save")
                            .outline()
                            .icon(icon("check"))
                            .label("Enregistrer")
                            .disabled(!repo_dirty)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_update_repo(window, cx)
                            })),
                    ),
            )
            .child(muted(
                "Format : propriétaire/dépôt (exemple : noah/DFWGHub) ou URL GitHub complète. Vide : la variable DFWGHUB_UPDATE_REPO puis la valeur intégrée au binaire sont utilisées.",
                pal,
            ));

        // ---------- État de la mise à jour ----------
        let mut status_content = v_flex().w_full().gap_2();
        match &status {
            UpdateStatus::Idle => {
                status_content =
                    status_content.child(muted("Aucune vérification effectuée pour le moment.", pal));
            }
            UpdateStatus::NotConfigured => {
                status_content = status_content.child(callout(
                    cx,
                    Tone::Info,
                    "Aucun dépôt configuré : renseignez le dépôt GitHub ci-dessus puis cliquez sur « Rechercher une mise à jour ».",
                ));
            }
            UpdateStatus::Checking => {
                status_content = status_content
                    .child(muted("Recherche de la dernière release sur GitHub…", pal));
            }
            UpdateStatus::UpToDate { latest } => {
                status_content = status_content.child(callout(
                    cx,
                    Tone::Success,
                    format!("DFWGHub est à jour : la dernière release est {latest}."),
                ));
            }
            UpdateStatus::Available(release) => {
                let published: String = release.published_at.chars().take(10).collect();
                let when = if published.len() == 10 {
                    format!(" (publiée le {published})")
                } else {
                    String::new()
                };
                status_content = status_content
                    .child(callout(
                        cx,
                        Tone::Accent,
                        format!(
                            "Nouvelle version disponible : {} ({}){when}.",
                            release.tag, release.version
                        ),
                    ))
                    .child(kv_row(
                        pal,
                        "Fichier",
                        div()
                            .font_family(widgets::MONO)
                            .text_caption()
                            .child(format!(
                                "{} ({})",
                                release.asset_name,
                                human_bytes(release.asset_size)
                            )),
                    ));
                let notes = release.notes.trim();
                if !notes.is_empty() {
                    let mut excerpt: String = notes.chars().take(2000).collect();
                    if notes.chars().count() > 2000 {
                        excerpt.push('…');
                    }
                    status_content = status_content.child(
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(
                                div()
                                    .text_caption()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.text_muted)
                                    .child("NOTES DE VERSION"),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .rounded(pal.control_radius)
                                    .border_1()
                                    .border_color(pal.border)
                                    .bg(pal.page)
                                    .p(px(12.))
                                    .text_body()
                                    .text_color(pal.text_primary)
                                    .child(excerpt),
                            ),
                    );
                }
            }
            UpdateStatus::Downloading {
                version,
                received,
                total,
            } => {
                let fraction = if *total > 0 {
                    *received as f32 / *total as f32
                } else {
                    0.0
                };
                let label = if *total > 0 {
                    format!(
                        "Téléchargement de {version} : {} / {} ({} %)",
                        human_bytes(*received),
                        human_bytes(*total),
                        (fraction * 100.0).round() as u32
                    )
                } else {
                    format!(
                        "Téléchargement de {version} : {} reçus…",
                        human_bytes(*received)
                    )
                };
                status_content = status_content
                    .child(muted(label, pal))
                    .child(progress_bar(pal, fraction, theme::accent()));
            }
            UpdateStatus::Ready { version } => {
                status_content = status_content.child(callout(
                    cx,
                    Tone::Success,
                    format!("Version {version} installée : redémarrage de DFWGHub…"),
                ));
            }
            UpdateStatus::Restarting => {
                status_content = status_content.child(callout(
                    cx,
                    Tone::Info,
                    "DFWGHub redémarre avec la nouvelle version…",
                ));
            }
            UpdateStatus::Error { message } => {
                status_content = status_content
                    .child(callout(cx, Tone::Danger, SharedString::from(message.clone())));
            }
        }

        let checking = matches!(status, UpdateStatus::Checking);
        let mut actions = h_flex()
            .w_full()
            .flex_wrap()
            .gap_2()
            .items_center()
            .pt(px(2.))
            .child(
                control_button("update-check")
                    .outline()
                    .icon(icon("refresh-cw"))
                    .label("Rechercher une mise à jour")
                    .loading(checking)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.check_updates(cx))),
            );
        if let UpdateStatus::Available(release) = &status {
            actions = actions.child(
                control_button("update-install")
                    .primary()
                    .icon(icon("download"))
                    .label(format!("Installer la version {}", release.version))
                    .on_click(cx.listener(|this, _, _, cx| this.install_update(cx))),
            );
        }
        status_content = status_content.child(actions).child(muted(
            "L'installation télécharge l'exécutable portable dans le dossier temporaire, renomme l'exécutable courant (DFWGHub.exe.old, supprimé au redémarrage), le remplace, relance DFWGHub puis ferme cette fenêtre. Aucune signature n'est vérifiée au-delà du HTTPS ; l'installateur NSIS n'est pas utilisé par cette mise à jour.",
            pal,
        ));

        let columns = h_flex()
            .w_full()
            .items_start()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(version_panel)
                    .child(panel(
                        pal,
                        "Dépôt GitHub des releases",
                        "github",
                        repo_content,
                    )),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(panel(pal, "Mise à jour", "circle-arrow-up", status_content)),
            );

        v_flex()
            .size_full()
            .gap_3()
            .child(header)
            .child(Self::scroll_area("scroll-updates", columns))
            .into_any_element()
    }
}