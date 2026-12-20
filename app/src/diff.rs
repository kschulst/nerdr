//! The diff of a terminal's folder, from jetdiff, shown in place of the terminal.

use std::borrow::Cow;
use std::path::Path;

use gpui::{App, AppContext, AssetSource, Entity, SharedString};
use jetdiff_ui::RepoView;
use jetdiff_viewmodel::theme::{DiffColors, Palette, Pill};
use jetdiff_viewmodel::{Rgba, SyntaxStyle, Theme, Token};
use nerdr_core_protocol::display::Rgb;

use crate::theme::mix;

pub type Diff = Result<Entity<RepoView>, String>;

/// What a diff is read from, so a terminal that has moved to another folder gets that folder's diff.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub folder: std::path::PathBuf,
    pub pr: Option<String>,
}

pub fn setup(font_size: f32, t: &crate::theme::Theme, cx: &mut App) {
    jetdiff_ui::load_font(cx);
    let keys = jetdiff_ui::key_bindings(cx);
    cx.bind_keys(keys);
    if let Ok(config) = jetdiff_app::config::load() {
        let mut settings = jetdiff_ui::Settings::new(&config, env!("CARGO_PKG_VERSION"));
        settings.theme = jetdiff_ui::UiTheme::new(&theme(t));
        settings.font_size = font_size;
        settings.compact_keymap_bar = true;
        settings.flat_file_list = true;
        cx.set_global(settings);
    }
}

/// jetdiff's theme in the colors of the terminal, so the diff looks like the rest of the app.
fn theme(t: &crate::theme::Theme) -> Theme {
    let bg = t.background;
    let fg = t.foreground;
    let gray = |amount| t.ink(bg, amount);
    let [red, green, yellow, blue, magenta, cyan] = [1, 2, 3, 4, 5, 6].map(|i| t.ansi[i]);
    let diff = |c| DiffColors::new(rgba(mix(bg, c, 0.25)), rgba(mix(bg, c, 0.2)), rgba(bg));
    let pill = |c| Pill { background: rgba(mix(bg, c, 0.2)), text: rgba(c) };
    let mut theme = Theme::built_in();
    theme.editor_bg = rgba(bg);
    theme.editor_fg = rgba(fg);
    theme.line_number = rgba(gray(0.35));
    theme.cursor_row_line_number = rgba(fg);
    theme.cursor_row_gutter = rgba(mix(bg, yellow, 0.5));
    theme.indent_guide = rgba(gray(0.08));
    theme.fold_wave = rgba(gray(0.25));
    theme.tree_selection = rgba(gray(0.14));
    theme.tree_selection_inactive = rgba(gray(0.08));
    theme.commit_graph = rgba(cyan);
    theme.file_added = rgba(green);
    theme.file_deleted = rgba(gray(0.35));
    theme.file_modified = rgba(blue);
    theme.added = diff(green);
    theme.deleted = diff(red);
    theme.modified = diff(blue);
    theme.palette = Palette {
        page: rgba(bg),
        surface: rgba(bg),
        border: rgba(gray(0.18)),
        selected: rgba(gray(0.14)),
        code_background: rgba(gray(0.07)),
        file_header: rgba(gray(0.07)),
        strong: rgba(t.ansi[15]),
        primary: rgba(fg),
        body: rgba(fg),
        secondary: rgba(t.ansi[7]),
        muted: rgba(gray(0.55)),
        step_number: rgba(gray(0.45)),
        accent: rgba(t.accent),
        button: rgba(t.accent),
        button_text: rgba(bg),
        read: rgba(green),
        key_dot: rgba(t.accent),
        added_pill: pill(green),
        deleted_pill: pill(red),
        decision_tag: pill(yellow),
        divergence_tag: pill(blue),
        limitation_tag: pill(t.accent),
        untested_tag: pill(magenta),
        upkeep_tag: pill(fg),
        warning: pill(t.accent),
        key_label_background: rgba(gray(0.08)),
        key_label_border: rgba(gray(0.16)),
        tree_guide_line: rgba(gray(0.1)),
    };
    theme.with_syntax(|token| {
        let color = match token {
            Token::Keyword | Token::SelfValue => magenta,
            Token::String => green,
            Token::Escape => t.ansi[13],
            Token::Number | Token::Constant => t.accent,
            Token::Comment | Token::DocComment | Token::Punctuation => gray(0.55),
            Token::Function | Token::FunctionCall | Token::Macro => blue,
            Token::Type | Token::Struct | Token::Enum | Token::EnumVariant | Token::Metadata | Token::Attribute => yellow,
            Token::Property | Token::Crate => fg,
            Token::Tag => cyan,
            Token::Operator | Token::QOperator => t.ansi[14],
            Token::Link => t.ansi[12],
            Token::Heading | Token::Strong | Token::Emphasis => red,
        };
        let bold = matches!(token, Token::Heading | Token::Strong);
        SyntaxStyle { color: rgba(color), bold, italic: token == Token::Emphasis }
    })
}

fn rgba(c: Rgb) -> Rgba {
    [c.r, c.g, c.b, 255]
}

/// What git gave in the background, for `open` on the main thread, since jetdiff's `RepoSource`
/// can't be sent from another.
pub enum Read {
    Folder(jetdiff_app::RepoRead),
    PullRequest(jetdiff_git::Repo),
}

/// Git takes seconds in a large repo, and `gh` and `git fetch` for a PR too.
pub fn read(folder: &Path, pr: Option<&str>) -> Result<Read, String> {
    if let Some(path) = crate::shell_env::var("PATH") {
        jetdiff_git::set_path(path);
    }
    if let Some(url) = pr {
        let pr = jetdiff_git::PullRequest::parse(url).ok_or_else(|| format!("{url} er ikke en PR"))?;
        let repo = jetdiff_git::Repo::pull_request(folder, &pr).map_err(|e| format!("Fikk ikke hentet {url}: {e}"))?;
        return Ok(Read::PullRequest(repo));
    }
    if !folder.ancestors().any(|dir| dir.join(".git").exists()) {
        return Err(format!("{} er ikke et git-repo", folder.display()));
    }
    let read = jetdiff_app::RepoSource::open_job(folder).run().map_err(|e| format!("Ingen diff for {}: {e}", folder.display()))?;
    Ok(Read::Folder(read))
}

/// For the diffs opened from now on.
pub fn set_theme(t: &crate::theme::Theme, cx: &mut App) {
    if cx.has_global::<jetdiff_ui::Settings>() {
        cx.global_mut::<jetdiff_ui::Settings>().theme = jetdiff_ui::UiTheme::new(&theme(t));
    }
}

/// Where `ResetZoom` goes back to in the diffs opened from now on.
pub fn set_font_size(font_size: f32, cx: &mut App) {
    if cx.has_global::<jetdiff_ui::Settings>() {
        cx.global_mut::<jetdiff_ui::Settings>().font_size = font_size;
    }
}

/// `font_size` is the zoom the terminal has now. `Settings.font_size` is where `ResetZoom` goes
/// back to, so it is only lent to `RepoView::new`.
pub fn open(read: Read, font_size: f32, cx: &mut App) -> Diff {
    if !cx.has_global::<jetdiff_ui::Settings>() {
        return Err(jetdiff_app::config::load().err().unwrap_or_default());
    }
    let (source, commits) = match read {
        Read::Folder(read) => {
            let (source, commits) = jetdiff_app::RepoSource::from_open_job(read);
            (source, Some(commits))
        }
        Read::PullRequest(repo) => {
            (jetdiff_app::RepoSource::pull_request(repo).map_err(|e| format!("Ingen diff for PR-en: {e}"))?, None)
        }
    };
    let base = std::mem::replace(&mut cx.global_mut::<jetdiff_ui::Settings>().font_size, font_size);
    let view = cx.new(|cx| RepoView::new(source, commits, cx));
    cx.global_mut::<jetdiff_ui::Settings>().font_size = base;
    Ok(view)
}

/// `#12` from a link to the PR.
pub fn pr_number(url: &str) -> Option<u32> {
    jetdiff_git::PullRequest::parse(url).map(|pr| pr.number)
}

/// GPUI takes one asset source, and both nerdr and jetdiff have icons.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        match crate::topbar::Icons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => jetdiff_ui::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        jetdiff_ui::Assets.list(path)
    }
}
