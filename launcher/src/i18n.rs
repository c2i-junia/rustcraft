//! The launcher's texts, in English and French, side by side. `Texts` has a field per text:
//! each is written once with both its languages, so neither can lack one.

use crate::config::Language;

macro_rules! texts {
    ($($key:ident: $en:literal, $fr:literal;)*) => {
        pub struct Texts {
            $(pub $key: &'static str,)*
        }

        pub static EN: Texts = Texts { $($key: $en,)* };
        pub static FR: Texts = Texts { $($key: $fr,)* };

        /// Every text in both languages: for the tests.
        #[cfg(test)]
        pub fn pairs() -> Vec<(&'static str, &'static str, &'static str)> {
            vec![$((stringify!($key), $en, $fr),)*]
        }
    };
}

texts! {
    launcher: "Launcher", "Launcher";
    nav_game: "Rustcraft", "Rustcraft";
    nav_news: "What's new", "Nouveautés";
    nav_settings: "Settings", "Réglages";
    tab_play: "Play", "Jouer";
    tab_installations: "Installations", "Installations";
    tab_patch_notes: "Patch notes", "Notes de version";
    account_signed_in: "Rustcraft account", "Compte Rustcraft";
    not_signed_in: "Not signed in", "Non connecté";
    sign_in_from_game: "Sign in from the game", "Connexion depuis le jeu";
    player: "Player", "Joueur";
    friends_online: "Friends online · {}", "Amis en ligne · {}";
    join: "Join", "Rejoindre";
    join_hint: "Play the official server and join {}", "Jouer au serveur officiel et rejoindre {}";
    downloading_version: "{} · {} %", "{} · {} %";
    show_download: "Show this download", "Voir ce téléchargement";
    launcher_update: "Update the launcher to {}", "Mettre à jour le launcher en {}";
    restart_to_update: "Restart the launcher", "Redémarrer le launcher";
    offline: "Offline: last known versions", "Hors ligne : dernières versions connues";
    play: "PLAY", "JOUER";
    install: "INSTALL", "INSTALLER";
    update: "UPDATE", "METTRE À JOUR";
    playing: "PLAYING", "EN JEU";
    size_to_download: "{} to download", "{} à télécharger";
    downloading_progress: "Downloading {} % · {} / {}", "Téléchargement {} % · {} / {}";
    stage_verify: "Checking the SHA-256", "Vérification du SHA-256";
    stage_unpack: "Unpacking", "Décompression";
    cancel: "Cancel", "Annuler";
    resumes_later: "An interrupted download resumes where it stopped.", "Un téléchargement interrompu reprend où il s'était arrêté.";
    read_patch_notes: "Read the patch notes", "Lire les notes de version";
    manage_installations: "Manage installations", "Gérer les installations";
    channel_stable: "Stable", "Stable";
    channel_nightly: "Nightly", "Nightly";
    channel_official: "Official server", "Serveur officiel";
    reading_index: "Reading the list of versions…", "Lecture de la liste des versions…";
    no_version_for_installation: "No version to play for this installation.", "Aucune version à jouer pour cette installation.";
    search_installations: "Search installations", "Chercher une installation";
    sort_by: "Sort by", "Trier par";
    sort_last_played: "Last played", "Dernière partie";
    sort_name: "Name", "Nom";
    new_installation: "New installation", "Nouvelle installation";
    no_installation_found: "No installation matches.", "Aucune installation ne correspond.";
    versions_on_disk: "{} versions on disk · {}", "{} versions sur le disque · {}";
    downloading_percent: "downloading {} %", "téléchargement {} %";
    last_played: "played {}", "jouée {}";
    never_played: "never played", "jamais lancée";
    no_version_yet: "no version yet", "pas encore de version";
    play_short: "Play", "Jouer";
    playing_short: "Playing", "En jeu";
    open_folder: "Open the game folder", "Ouvrir le dossier du jeu";
    more_actions: "More actions", "Plus d'actions";
    edit: "Edit", "Modifier";
    duplicate: "Duplicate", "Dupliquer";
    copy_of: "{} (copy)", "{} (copie)";
    delete: "Delete", "Supprimer";
    edit_installation: "Edit installation", "Modifier l'installation";
    new_installation_name: "My installation", "Mon installation";
    icon: "Icon", "Icône";
    name: "Name", "Nom";
    version: "Version", "Version";
    latest_stable: "Latest release · {}", "Dernière version stable · {}";
    latest_nightly: "Latest nightly · {}", "Dernière nightly · {}";
    official_version: "The official server's version · {}", "La version du serveur officiel · {}";
    official_no_build: "no build speaks its protocol yet", "aucune version ne parle encore son protocole";
    hub_unreachable: "the hub does not answer", "le hub ne répond pas";
    fixed_version: "A fixed version", "Une version fixe";
    choose_version: "Choose a version", "Choisir une version";
    installed: "installed", "installée";
    game_folder: "Game folder", "Dossier du jeu";
    folder_own: "Its own folder", "Un dossier à elle";
    folder_copy: "Its own folder, with a copy of the game folder's worlds", "Un dossier à elle, avec une copie des mondes du dossier du jeu";
    folder_share: "The folder of another installation", "Le dossier d'une autre installation";
    folder_default: "The game's default folder", "Le dossier par défaut du jeu";
    more_options: "More options", "Plus d'options";
    game_arguments: "Game arguments", "Arguments du jeu";
    before_older_worlds: "Before this version opens older worlds", "Avant que cette version ouvre des mondes plus anciens";
    policy_ask: "Ask", "Demander";
    policy_backup: "Back them up", "Les sauvegarder";
    policy_play: "Play without a backup", "Jouer sans sauvegarde";
    save: "Save", "Enregistrer";
    create: "Create", "Créer";
    worlds_copied: "{} worlds copied", "{} mondes copiés";
    copy_failed: "Copy failed", "La copie a échoué";
    all_patch_notes: "← All patch notes", "← Toutes les notes";
    newer: "Newer →", "Plus récente →";
    older: "← Older", "← Plus ancienne";
    news_of_nightly: "What's new in the nightly of {}", "Nouveautés de la nightly du {}";
    news_of_version: "What's new in {}", "Nouveautés de la {}";
    release_page: "Release page", "Page de la version";
    reading_notes: "Reading the notes…", "Lecture des notes…";
    notes_unreachable: "The notes cannot be read", "Les notes sont illisibles";
    no_notes: "No notes to read yet.", "Pas encore de notes à lire.";
    index_unreachable: "The list of versions cannot be read", "La liste des versions est illisible";
    protocol_changed: "This version changes the network protocol: it only joins servers that speak it too.", "Cette version change le protocole réseau : elle ne rejoint que les serveurs qui le parlent aussi.";
    settings_launcher: "Launcher", "Launcher";
    settings_folder: "Files", "Fichiers";
    settings_about: "About", "À propos";
    language: "Language", "Langue";
    language_system: "System", "Système";
    keep_open: "Keep the launcher open while playing", "Garder le launcher ouvert pendant la partie";
    keep_open_hint: "Otherwise it is minimized when the game starts.", "Sinon, il est réduit au lancement du jeu.";
    show_nightly: "Show nightly builds", "Afficher les nightlies";
    show_nightly_hint: "In the patch notes and the versions of an installation.", "Dans les notes de version et les versions d'une installation.";
    launcher_folder: "Launcher folder", "Dossier du launcher";
    open: "Open", "Ouvrir";
    index_read_ago: "List of versions read {} min ago", "Liste des versions lue il y a {} min";
    fonts_credit: "Fonts: Pixelify Sans and Rubik, under the SIL Open Font License.", "Polices : Pixelify Sans et Rubik, sous licence SIL Open Font License.";
    older_worlds_title: "{} worlds come from an older version", "{} mondes viennent d'une version plus ancienne";
    older_worlds_explain: "Before {} opens this folder: the game saves these worlds in its own format as soon as you open them, and older versions then refuse them.", "Avant que {} ouvre ce dossier : le jeu enregistre ces mondes dans son format dès que vous les ouvrez, et les versions plus anciennes les refusent ensuite.";
    format_n: "format {}", "format {}";
    format_unknown: "format unknown", "format inconnu";
    backup_then_play: "Back them up, then play (recommended)", "Les sauvegarder, puis jouer (recommandé)";
    play_without_backup: "Play without a backup", "Jouer sans sauvegarde";
    always_for_installation: "Always do so for this installation", "Toujours faire ainsi pour cette installation";
    backups_kept: "Backups kept: the last 3 of each world, in backups/.", "Sauvegardes gardées : les 3 dernières par monde, dans backups/.";
    backup_and_play: "Back up and play", "Sauvegarder et jouer";
    game_stopped: "Rustcraft stopped", "Rustcraft s'est arrêté";
    exit_code: "exit code {}", "code {}";
    killed: "killed", "tué";
    after_minutes: "after {} min of play", "après {} min de jeu";
    end_of_log: "End of the log · {}", "Fin du journal · {}";
    relaunch: "Relaunch", "Relancer";
    play_previous: "Play {}", "Jouer la {}";
    same_worlds: "Installed already, same worlds", "Déjà installée, mêmes mondes";
    copy_report: "Copy the report", "Copier le rapport";
    copied: "Copied", "Copié";
    copy_report_hint: "Version, commit, system and end of the log, ready to paste in an issue", "Version, commit, système et fin du journal, prêts à coller dans une issue";
    open_log: "Open the whole log", "Ouvrir le journal complet";
    close: "Close", "Fermer";
    delete_title: "Delete {}?", "Supprimer {} ?";
    delete_explain: "The installation goes; its version stays on disk until no installation uses it.", "L'installation disparaît ; sa version reste sur le disque tant qu'une autre l'utilise.";
    delete_blocked: "{} installations share its folder: point them elsewhere first.", "{} installations partagent son dossier : changez-les d'abord.";
    delete_worlds_too: "Delete its worlds too", "Supprimer aussi ses mondes";
    save_failed: "The settings cannot be saved", "Impossible d'enregistrer les réglages";
    unknown_version: "Unknown version", "Version inconnue";
    no_build_for_system: "This version has no build for this system.", "Cette version n'a pas de build pour ce système.";
    already_running: "This installation is in game already.", "Cette installation est déjà en jeu.";
    no_index_yet: "The list of versions is not read yet: check the connection.", "La liste des versions n'est pas encore lue : vérifiez la connexion.";
    no_build_for_official: "No build of the index speaks the official server's protocol yet.", "Aucune version de l'index ne parle encore le protocole du serveur officiel.";
    worlds_too_new: "{} worlds come from a newer version: this one will not open them.", "{} mondes viennent d'une version plus récente : celle-ci ne les ouvrira pas.";
    backup_failed: "Backup failed for", "Sauvegarde impossible pour";
    settings_sync_failed: "The shared settings could not be copied", "Les réglages partagés n'ont pas pu être copiés";
    launch_failed: "The game cannot start", "Le jeu ne peut pas démarrer";
    open_failed: "Cannot open", "Impossible d'ouvrir";
    install_failed: "Installation failed for", "Installation impossible pour";
    update_failed: "The launcher update failed", "La mise à jour du launcher a échoué";
    join_needs_newer: "This version of the game cannot join a friend at start: it opens on the official server.", "Cette version du jeu ne sait pas rejoindre un ami au lancement : elle ouvre le serveur officiel.";
    just_now: "just now", "à l'instant";
    minutes_ago: "{} min ago", "il y a {} min";
    hours_ago: "{} h ago", "il y a {} h";
    days_ago: "{} days ago", "il y a {} jours";
}

/// The texts of `language`, or of the system's when `None`: French for a French system,
/// English for any other.
pub fn texts(language: Option<Language>) -> &'static Texts {
    let french = match language {
        Some(language) => language == Language::French,
        None => sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("fr")),
    };
    if french {
        &FR
    } else {
        &EN
    }
}

/// `template` with each `{}` replaced by the next of `values`.
pub fn fill(template: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut values = values.iter();
    let mut rest = template;
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        out.push_str(values.next().copied().unwrap_or(""));
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// How long ago `at` (seconds since 1970) was.
pub fn ago(t: &Texts, at: u64) -> String {
    let seconds = crate::config::now().saturating_sub(at);
    match seconds {
        0..60 => t.just_now.to_string(),
        60..3600 => fill(t.minutes_ago, &[&(seconds / 60).to_string()]),
        3600..86400 => fill(t.hours_ago, &[&(seconds / 3600).to_string()]),
        _ => fill(t.days_ago, &[&(seconds / 86400).to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_fill_their_places_in_order() {
        assert_eq!(fill("{} of {}", &["a", "b"]), "a of b");
        assert_eq!(fill("no place", &["a"]), "no place");
        assert_eq!(fill("{} and {}", &["a"]), "a and ");
    }

    #[test]
    fn both_languages_have_the_same_places_in_each_text() {
        // A text whose translation lost or gained a `{}` would show a value in the wrong place
        for (key, en, fr) in pairs() {
            assert_eq!(en.matches("{}").count(), fr.matches("{}").count(), "{key}");
        }
    }

    #[test]
    fn no_text_is_empty_or_shouts() {
        // The interface is sober: no empty label, no exclamation mark
        for (key, en, fr) in pairs() {
            for text in [en, fr] {
                assert!(!text.trim().is_empty(), "{key}");
                assert!(!text.contains('!'), "{key}: {text}");
            }
        }
    }
}
