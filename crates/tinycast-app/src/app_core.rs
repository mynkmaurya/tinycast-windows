use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tinycast_core::backup::TinycastBackupBundle;
use tinycast_core::calculator::{evaluate, CalcResult, CurrencyRates};
use tinycast_core::clipboard_model::{ClipboardFilter, ClipboardItem, ClipboardKind};
use tinycast_core::emoji::{apply_skin_tone, search_emojis, SkinTone};
use tinycast_core::file_search::{search_files, FileFilter, IndexedFile};
use tinycast_core::notes::NoteDocument;
use tinycast_core::quicklinks::Quicklink;
use tinycast_core::search::{fuzzy_match, AppEntry, EntryKind, LauncherRankingStore, SearchText};
use tinycast_core::settings::AppSettings;
use tinycast_core::snippets::{expand_snippet, ExpansionContext, Snippet};
use tinycast_core::system_actions::{ConfirmationPolicy, SystemActionId};
use tinycast_core::window_model::{WindowActionMemory, WindowCommandId, WindowCycle, WindowLayout};
use tinycast_win32::ai_http::stream_chat_completion;
use tinycast_win32::apps::{discover_applications, launch_target, reveal_in_explorer, settings_catalog};
use tinycast_win32::calendar::{query_windows_appointments, MeetingEvent};
use tinycast_win32::clipboard::{capture_current_clipboard, inject_text, set_clipboard_text, ClipboardStore};
use tinycast_win32::dictionary::{DictionaryEntry, DictionaryStore};
use tinycast_win32::file_search::crawl_roots;
use tinycast_win32::secrets::get_secret;
use tinycast_win32::shell::{run_conpty_command, ShellEvent};
use tinycast_win32::system_actions::{run_system_action, SystemActionFeedback};
use tinycast_win32::uia_menu::{invoke_menu_item_by_title, list_foreground_menu_items, WindowsMenuItem};
use tinycast_win32::widgets::{current_now_playing, read_system_metrics, CpuTimesSnapshot, SystemMetrics};
use tinycast_win32::window_mgr::{execute_window_command, focus_window, list_windows, WindowInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppMode {
    RootLauncher,
    Clipboard,
    CalculatorHistory,
    FileSearch,
    Emoji,
    Dictionary,
    WindowSwitcher,
    MenuSearch,
    QuickAi,
    Snippets,
    Meetings,
}

impl AppMode {
    pub fn title(&self) -> &'static str {
        match self {
            Self::RootLauncher => "Tinycast",
            Self::Clipboard => "Clipboard History",
            Self::CalculatorHistory => "Calculator History",
            Self::FileSearch => "File Search",
            Self::Emoji => "Emoji & Symbols",
            Self::Dictionary => "Dictionary",
            Self::WindowSwitcher => "Switch Windows",
            Self::MenuSearch => "Menu Search",
            Self::QuickAi => "Quick AI",
            Self::Snippets => "Snippets",
            Self::Meetings => "Meetings",
        }
    }

    pub fn placeholder(&self) -> &'static str {
        match self {
            Self::RootLauncher => "Search apps, commands, math, >shell, ?word, ai...",
            Self::Clipboard => "Filter clipboard history (Tab to cycle type)...",
            Self::CalculatorHistory => "Previous calculations or enter new expression...",
            Self::FileSearch => "Search indexed files (Tab to cycle filter)...",
            Self::Emoji => "Search emoji by name or keyword...",
            Self::Dictionary => "Type an English word to define...",
            Self::WindowSwitcher => "Filter open windows...",
            Self::MenuSearch => "Search menu bar items of foreground window...",
            Self::QuickAi => "Ask AI and press Enter to stream reply...",
            Self::Snippets => "Search text snippets...",
            Self::Meetings => "Filter upcoming calendar events...",
        }
    }
}

#[derive(Debug, Clone)]
pub enum RowPayload {
    Entry(AppEntry),
    Calc(CalcResult),
    Clipboard(ClipboardItem),
    File(IndexedFile),
    Emoji { glyph: String, name: String },
    Dict(DictionaryEntry),
    Window(WindowInfo),
    Menu(WindowsMenuItem),
    Snippet(Snippet),
    Quicklink(Quicklink),
    Meeting(MeetingEvent),
    Shell { command: String },
    AiPrompt { prompt: String },
    InfoOnly,
}

#[derive(Debug, Clone, Serialize)]
pub struct PaletteRowSummary {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub accessory: String,
}

#[derive(Debug, Clone)]
pub struct PaletteRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub accessory: String,
    pub payload: RowPayload,
}

impl PaletteRow {
    pub fn summary(&self) -> PaletteRowSummary {
        PaletteRowSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            badge: self.badge.clone(),
            accessory: self.accessory.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewCard {
    pub heading: String,
    pub body: String,
    pub left_chip: String,
    pub right_chip: String,
}

#[derive(Debug, Clone)]
pub enum ActionOutcome {
    None,
    HideAndStatus(String),
    Hud(SystemActionFeedback),
    SwitchMode(AppMode),
    OpenNotes,
    OpenSettings,
    OpenColorPicker,
    NeedConfirm {
        title: String,
        message: String,
        action_id: SystemActionId,
    },
    PreviewUpdated,
}

pub struct AppCore {
    pub data_dir: PathBuf,
    pub settings: AppSettings,
    pub ranking: LauncherRankingStore,
    pub base_entries: Vec<AppEntry>,
    pub discovered_apps: Vec<AppEntry>,
    pub quicklinks: Vec<Quicklink>,
    pub snippets: Vec<Snippet>,
    pub window_layouts: Vec<WindowLayout>,
    pub window_memory: WindowActionMemory,
    pub currency_rates: CurrencyRates,
    pub calc_history: Vec<CalcResult>,
    pub clipboard_store: Option<ClipboardStore>,
    pub dictionary_store: Option<DictionaryStore>,
    pub file_index: Vec<IndexedFile>,
    pub cached_windows: Vec<WindowInfo>,
    pub cached_menus: Vec<WindowsMenuItem>,
    pub cached_meetings: Vec<MeetingEvent>,
    pub mode: AppMode,
    pub query: String,
    pub selected_idx: usize,
    pub rows: Vec<PaletteRow>,
    pub preview: Option<PreviewCard>,
    pub clipboard_filter: ClipboardFilter,
    pub file_filter: FileFilter,
    pub last_frontmost_hwnd: Option<isize>,
    pub last_ai_response: Option<String>,
    pub last_metrics: Option<SystemMetrics>,
    pub last_cpu_snap: Option<CpuTimesSnapshot>,
    pub last_now_playing: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredCalcEntry {
    expression: String,
    display: String,
    copy_text: String,
    source_badge: String,
    target_badge: String,
}

impl From<&CalcResult> for StoredCalcEntry {
    fn from(r: &CalcResult) -> Self {
        Self {
            expression: r.expression.clone(),
            display: r.display.clone(),
            copy_text: r.copy_text.clone(),
            source_badge: r.source_badge.clone(),
            target_badge: r.target_badge.clone(),
        }
    }
}

impl From<StoredCalcEntry> for CalcResult {
    fn from(s: StoredCalcEntry) -> Self {
        Self {
            expression: s.expression,
            display: s.display,
            copy_text: s.copy_text,
            source_badge: s.source_badge,
            target_badge: s.target_badge,
        }
    }
}

impl AppCore {
    pub fn open(data_dir: PathBuf, discover_apps: bool) -> Self {
        let _ = std::fs::create_dir_all(&data_dir);
        let settings = load_json::<AppSettings>(&data_dir.join("settings.json")).unwrap_or_default();
        let ranking =
            load_json::<LauncherRankingStore>(&data_dir.join("ranking.json")).unwrap_or_default();
        let quicklinks =
            load_json::<Vec<Quicklink>>(&data_dir.join("quicklinks.json")).unwrap_or_default();
        let snippets =
            load_json::<Vec<Snippet>>(&data_dir.join("snippets.json")).unwrap_or_else(default_snippets);
        let window_layouts =
            load_json::<Vec<WindowLayout>>(&data_dir.join("layouts.json")).unwrap_or_default();
        let calc_history = load_json::<Vec<StoredCalcEntry>>(&data_dir.join("calc_history.json"))
            .unwrap_or_default()
            .into_iter()
            .map(Into::into)
            .collect();

        let clipboard_store = ClipboardStore::open(&data_dir.join("clipboard.sqlite3")).ok();
        let dictionary_store = DictionaryStore::open(&data_dir.join("dictionary.sqlite3")).ok();

        let base_entries = build_builtin_catalog();
        let discovered_apps = if discover_apps {
            let mut apps = discover_applications();
            apps.extend(settings_catalog());
            apps
        } else {
            settings_catalog()
        };

        let (_, snap) = read_system_metrics(None);
        let mut core = Self {
            data_dir,
            settings,
            ranking,
            base_entries,
            discovered_apps,
            quicklinks,
            snippets,
            window_layouts,
            window_memory: WindowActionMemory::default(),
            currency_rates: CurrencyRates::default(),
            calc_history,
            clipboard_store,
            dictionary_store,
            file_index: Vec::new(),
            cached_windows: Vec::new(),
            cached_menus: Vec::new(),
            cached_meetings: Vec::new(),
            mode: AppMode::RootLauncher,
            query: String::new(),
            selected_idx: 0,
            rows: Vec::new(),
            preview: None,
            clipboard_filter: ClipboardFilter::All,
            file_filter: FileFilter::All,
            last_frontmost_hwnd: None,
            last_ai_response: None,
            last_metrics: None,
            last_cpu_snap: Some(snap),
            last_now_playing: None,
        };
        core.rebuild_rows();
        core
    }

    pub fn reload_settings(&mut self) {
        if let Some(s) = load_json::<AppSettings>(&self.data_dir.join("settings.json")) {
            self.settings = s;
        }
    }

    pub fn save_settings(&self) {
        save_json(&self.data_dir.join("settings.json"), &self.settings);
    }

    pub fn toggle_compact_mode(&mut self) {
        self.settings.appearance.compact_mode = !self.settings.appearance.compact_mode;
        self.save_settings();
    }

    pub fn save_ranking(&self) {
        save_json(&self.data_dir.join("ranking.json"), &self.ranking);
    }

    pub fn refresh_apps_and_files(&mut self) {
        let mut apps = discover_applications();
        apps.extend(settings_catalog());
        self.discovered_apps = apps;
        let roots = self.resolved_file_scopes();
        self.file_index = crawl_roots(
            &roots,
            self.settings.file_search.include_hidden_files,
            &self.settings.file_search.ignore_patterns,
            8_000,
        );
        self.rebuild_rows();
    }

    pub fn resolved_file_scopes(&self) -> Vec<PathBuf> {
        if !self.settings.file_search.scopes.is_empty() {
            return self
                .settings
                .file_search
                .scopes
                .iter()
                .map(PathBuf::from)
                .collect();
        }
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.data_dir.clone());
        ["Desktop", "Documents", "Downloads"]
            .into_iter()
            .map(|sub| home.join(sub))
            .filter(|p| p.exists())
            .collect()
    }

    pub fn ensure_file_index_populated(&mut self) {
        if self.file_index.is_empty() {
            let roots = self.resolved_file_scopes();
            self.file_index = crawl_roots(
                &roots,
                self.settings.file_search.include_hidden_files,
                &self.settings.file_search.ignore_patterns,
                6_000,
            );
        }
    }

    pub fn capture_clipboard_change(&mut self) -> bool {
        if !self.settings.clipboard.enabled {
            return false;
        }
        let Some(ref store) = self.clipboard_store else {
            return false;
        };
        if let Some(item) = capture_current_clipboard(&self.settings.clipboard.disabled_apps) {
            if store.insert_or_bump(&item).is_ok() {
                if self.mode == AppMode::Clipboard {
                    self.rebuild_rows();
                }
                return true;
            }
        }
        false
    }

    pub fn refresh_compact_widgets(&mut self) {
        let (metrics, snap) = read_system_metrics(self.last_cpu_snap);
        self.last_cpu_snap = Some(snap);
        self.last_metrics = Some(metrics);
        self.last_now_playing =
            current_now_playing().map(|np| format!("{} - {}", np.title, np.artist));
    }

    pub fn switch_mode(&mut self, mode: AppMode) {
        self.mode = mode;
        self.query.clear();
        self.selected_idx = 0;
        self.preview = None;
        match mode {
            AppMode::FileSearch => self.ensure_file_index_populated(),
            AppMode::WindowSwitcher => self.cached_windows = list_windows(),
            AppMode::MenuSearch => self.cached_menus = list_foreground_menu_items(150),
            AppMode::Meetings => self.cached_meetings = query_windows_appointments(72),
            _ => {}
        }
        self.rebuild_rows();
    }

    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.selected_idx = 0;
        self.rebuild_rows();
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.rows.is_empty() {
            self.selected_idx = 0;
            return;
        }
        let len = self.rows.len() as isize;
        let next = (self.selected_idx as isize + delta).clamp(0, len - 1);
        self.selected_idx = next as usize;
    }

    pub fn cycle_filter(&mut self) {
        match self.mode {
            AppMode::Clipboard => {
                self.clipboard_filter = match self.clipboard_filter {
                    ClipboardFilter::All => ClipboardFilter::Text,
                    ClipboardFilter::Text => ClipboardFilter::Images,
                    ClipboardFilter::Images => ClipboardFilter::Files,
                    ClipboardFilter::Files => ClipboardFilter::Colors,
                    ClipboardFilter::Colors => ClipboardFilter::All,
                };
                self.selected_idx = 0;
                self.rebuild_rows();
            }
            AppMode::FileSearch => {
                self.file_filter = match self.file_filter {
                    FileFilter::All => FileFilter::Folders,
                    FileFilter::Folders => FileFilter::Documents,
                    FileFilter::Documents => FileFilter::Images,
                    FileFilter::Images => FileFilter::Code,
                    FileFilter::Code => FileFilter::All,
                };
                self.selected_idx = 0;
                self.rebuild_rows();
            }
            _ => {}
        }
    }

    pub fn parsed_window_cycle(&self) -> WindowCycle {
        match self.settings.window_management.cycle.as_str() {
            "off" => WindowCycle::Off,
            "halvesThirds" => WindowCycle::HalvesThirds,
            _ => WindowCycle::HalvesThirdsTwoThirds,
        }
    }

    pub fn handle_deeplink(&mut self, uri: &str) -> ActionOutcome {
        let trimmed = uri.trim();
        let rest = trimmed
            .strip_prefix("tinycast://")
            .unwrap_or(trimmed);
        let (path, qs) = rest.split_once('?').unwrap_or((rest, ""));
        let mut params: HashMap<String, String> = HashMap::new();
        for pair in qs.split('&').filter(|s| !s.is_empty()) {
            if let Some((k, v)) = pair.split_once('=') {
                params.insert(k.to_ascii_lowercase(), percent_decode(v));
            }
        }
        match path.trim_matches('/').to_ascii_lowercase().as_str() {
            "clipboard" => {
                self.switch_mode(AppMode::Clipboard);
                ActionOutcome::SwitchMode(AppMode::Clipboard)
            }
            "emoji" => {
                self.switch_mode(AppMode::Emoji);
                ActionOutcome::SwitchMode(AppMode::Emoji)
            }
            "files" => {
                self.switch_mode(AppMode::FileSearch);
                ActionOutcome::SwitchMode(AppMode::FileSearch)
            }
            "dictionary" => {
                self.switch_mode(AppMode::Dictionary);
                if let Some(q) = params.get("q") {
                    self.set_query(q);
                }
                ActionOutcome::SwitchMode(AppMode::Dictionary)
            }
            "ai" => {
                self.switch_mode(AppMode::QuickAi);
                if let Some(q) = params.get("q") {
                    self.set_query(q);
                }
                ActionOutcome::SwitchMode(AppMode::QuickAi)
            }
            "notes" => ActionOutcome::OpenNotes,
            "settings" => ActionOutcome::OpenSettings,
            "color-picker" => ActionOutcome::OpenColorPicker,
            _ => {
                self.switch_mode(AppMode::RootLauncher);
                if let Some(q) = params.get("q") {
                    self.set_query(q);
                }
                ActionOutcome::SwitchMode(AppMode::RootLauncher)
            }
        }
    }

    pub fn rebuild_rows(&mut self) {
        self.rows.clear();
        self.preview = None;
        let q = self.query.trim().to_string();

        match self.mode {
            AppMode::RootLauncher => self.rebuild_root(&q),
            AppMode::Clipboard => self.rebuild_clipboard(&q),
            AppMode::CalculatorHistory => self.rebuild_calc_history(&q),
            AppMode::FileSearch => self.rebuild_files(&q),
            AppMode::Emoji => self.rebuild_emoji(&q),
            AppMode::Dictionary => self.rebuild_dictionary(&q),
            AppMode::WindowSwitcher => self.rebuild_windows(&q),
            AppMode::MenuSearch => self.rebuild_menus(&q),
            AppMode::QuickAi => self.rebuild_quick_ai(&q),
            AppMode::Snippets => self.rebuild_snippets(&q),
            AppMode::Meetings => self.rebuild_meetings(&q),
        }

        if self.selected_idx >= self.rows.len() {
            self.selected_idx = 0;
        }
    }

    fn rebuild_root(&mut self, q: &str) {
        // 1. Direct ConPTY shell prefix `> cmd`
        if let Some(cmd) = q.strip_prefix('>') {
            let trimmed = cmd.trim();
            self.rows.push(PaletteRow {
                id: "shell:run".into(),
                title: if trimmed.is_empty() {
                    "Run PowerShell Command...".into()
                } else {
                    format!("Run PowerShell: {trimmed}")
                },
                subtitle: "ConPTY sandboxed execution".into(),
                badge: "Shell".into(),
                accessory: "Enter".into(),
                payload: RowPayload::Shell {
                    command: trimmed.to_string(),
                },
            });
            return;
        }

        // 2. Inline Dictionary prefix `? word` or `def word`
        if let Some(word) = q
            .strip_prefix("? ")
            .or_else(|| q.strip_prefix("def "))
            .or_else(|| q.strip_prefix("define "))
        {
            self.rebuild_dictionary(word.trim());
            return;
        }

        // 3. Inline Quick AI prefix `ai prompt`
        if let Some(prompt) = q.strip_prefix("ai ") {
            self.rebuild_quick_ai(prompt.trim());
            return;
        }

        // 4. Inline Calculator evaluation
        let calc_expr = q.strip_prefix('=').map(str::trim).unwrap_or(q);
        if let Some(calc) = evaluate(calc_expr, Utc::now(), &self.currency_rates) {
            self.preview = Some(PreviewCard {
                heading: calc.display.clone(),
                body: format!("Expression: {}", calc.expression),
                left_chip: calc.source_badge.clone(),
                right_chip: calc.target_badge.clone(),
            });
            self.rows.push(PaletteRow {
                id: format!("calc:{}", calc.expression),
                title: calc.display.clone(),
                subtitle: format!("Copy result ({} -> {})", calc.source_badge, calc.target_badge),
                badge: "Calculator".into(),
                accessory: "Copy".into(),
                payload: RowPayload::Calc(calc),
            });
        }

        // 5. Scored root entries (apps + system settings + system actions + window commands + commands + quicklinks + snippets)
        let now_secs = Utc::now().timestamp() as f64;
        let resolved_q = self
            .settings
            .aliases
            .get(&q.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or(q);
        let st_q = SearchText::new(resolved_q);

        let mut scored: Vec<(i64, AppEntry, Option<Quicklink>)> = Vec::new();
        for entry in self.base_entries.iter().chain(self.discovered_apps.iter()) {
            if let Some(score) = entry.score_query(&st_q, resolved_q, &self.ranking, now_secs) {
                let fav_boost = if self.settings.favorites.iter().any(|f| f == &entry.id) {
                    5_000_000
                } else {
                    0
                };
                scored.push((score + fav_boost, entry.clone(), None));
            }
        }

        for ql in &self.quicklinks {
            if !ql.is_enabled || !ql.shows_in_root_search {
                continue;
            }
            let entry = AppEntry {
                id: format!("ql:{}", ql.id),
                name: ql.name.clone(),
                target: ql.link.clone(),
                kind: EntryKind::Quicklink,
                subtitle: Some(ql.link.clone()),
                aliases: Vec::new(),
            };
            if let Some(score) = entry.score_query(&st_q, resolved_q, &self.ranking, now_secs) {
                scored.push((score, entry, Some(ql.clone())));
            }
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));

        for (_, entry, ql_opt) in scored.into_iter().take(48) {
            let accessory = match entry.kind {
                EntryKind::Command => "Open",
                EntryKind::WindowCommand => "Window",
                EntryKind::SystemAction => "Action",
                EntryKind::SystemSettings => "Settings",
                _ => "Open",
            }
            .to_string();
            let id = entry.id.clone();
            let title = entry.name.clone();
            let subtitle = entry
                .subtitle
                .clone()
                .unwrap_or_else(|| entry.target.clone());
            let badge = entry.kind.section_title().to_string();
            let payload = match ql_opt {
                Some(ql) => RowPayload::Quicklink(ql),
                None => RowPayload::Entry(entry),
            };
            self.rows.push(PaletteRow {
                id,
                title,
                subtitle,
                badge,
                accessory,
                payload,
            });
        }
    }

    fn rebuild_clipboard(&mut self, q: &str) {
        let Some(ref store) = self.clipboard_store else {
            return;
        };
        let items = store
            .list(q, self.clipboard_filter, 60)
            .unwrap_or_default();
        for item in items {
            let badge = match item.kind {
                ClipboardKind::Text => "Text",
                ClipboardKind::Image => "Image",
                ClipboardKind::File => "File",
                ClipboardKind::Color => "Color",
            };
            let title = item.preview_title();
            let sub = format!(
                "{}{}",
                if item.is_pinned() { "[Pinned] " } else { "" },
                item.source_app.as_deref().unwrap_or("Clipboard")
            );
            self.rows.push(PaletteRow {
                id: format!("clip:{}", item.id),
                title,
                subtitle: sub,
                badge: badge.to_string(),
                accessory: "Copy".to_string(),
                payload: RowPayload::Clipboard(item),
            });
        }
    }

    fn rebuild_calc_history(&mut self, q: &str) {
        if !q.is_empty() {
            if let Some(calc) = evaluate(q, Utc::now(), &self.currency_rates) {
                self.rows.push(PaletteRow {
                    id: format!("calc:live:{}", calc.expression),
                    title: calc.display.clone(),
                    subtitle: calc.expression.clone(),
                    badge: format!("{} -> {}", calc.source_badge, calc.target_badge),
                    accessory: "Copy".into(),
                    payload: RowPayload::Calc(calc),
                });
            }
        }
        for item in self.calc_history.iter().rev() {
            if !q.is_empty()
                && fuzzy_match(q, &item.expression).is_none()
                && fuzzy_match(q, &item.display).is_none()
            {
                continue;
            }
            self.rows.push(PaletteRow {
                id: format!("calc:hist:{}", item.expression),
                title: item.display.clone(),
                subtitle: item.expression.clone(),
                badge: item.target_badge.clone(),
                accessory: "Copy".into(),
                payload: RowPayload::Calc(item.clone()),
            });
        }
    }

    fn rebuild_files(&mut self, q: &str) {
        for f in search_files(&self.file_index, q, self.file_filter, 60) {
            self.rows.push(PaletteRow {
                id: format!("file:{}", f.path),
                title: f.name.clone(),
                subtitle: f.path.clone(),
                badge: if f.is_dir { "Folder" } else { "File" }.into(),
                accessory: "Reveal".into(),
                payload: RowPayload::File(f.clone()),
            });
        }
    }

    fn rebuild_emoji(&mut self, q: &str) {
        for e in search_emojis(q, None, 60) {
            let glyph = apply_skin_tone(e, SkinTone::Default);
            self.rows.push(PaletteRow {
                id: format!("emoji:{}", e.name),
                title: format!("{glyph}  {}", e.name),
                subtitle: e.keywords.replace(',', ", "),
                badge: e.category.to_string(),
                accessory: "Copy".into(),
                payload: RowPayload::Emoji {
                    glyph,
                    name: e.name.to_string(),
                },
            });
        }
    }

    fn rebuild_dictionary(&mut self, q: &str) {
        let Some(ref store) = self.dictionary_store else {
            return;
        };
        if q.is_empty() {
            self.rows.push(PaletteRow {
                id: "dict:hint".into(),
                title: "Type a word to define (e.g. ephemeral, pragmatic, idempotent)".into(),
                subtitle: "Offline SQLite Dictionary & Thesaurus".into(),
                badge: "Dictionary".into(),
                accessory: "".into(),
                payload: RowPayload::InfoOnly,
            });
            return;
        }
        if let Ok(entries) = store.lookup(q) {
            for e in entries {
                let syn = if e.synonyms.is_empty() {
                    String::new()
                } else {
                    format!(" | Synonyms: {}", e.synonyms.join(", "))
                };
                self.rows.push(PaletteRow {
                    id: format!("dict:{}:{}", e.word, e.part_of_speech),
                    title: format!("{} ({})", e.word, e.part_of_speech),
                    subtitle: format!("{}{syn}", e.definition),
                    badge: "Define".into(),
                    accessory: "Copy".into(),
                    payload: RowPayload::Dict(e),
                });
            }
        }
    }

    fn rebuild_windows(&mut self, q: &str) {
        for w in &self.cached_windows {
            if !q.is_empty()
                && fuzzy_match(q, &w.title).is_none()
                && fuzzy_match(q, &w.process_name).is_none()
            {
                continue;
            }
            self.rows.push(PaletteRow {
                id: format!("win:{}", w.hwnd),
                title: w.title.clone(),
                subtitle: format!("{} ({}x{})", w.process_name, w.visible_rect.width as i32, w.visible_rect.height as i32),
                badge: "Window".into(),
                accessory: "Focus".into(),
                payload: RowPayload::Window(w.clone()),
            });
        }
    }

    fn rebuild_menus(&mut self, q: &str) {
        for m in &self.cached_menus {
            if !q.is_empty() && fuzzy_match(q, &m.title).is_none() {
                continue;
            }
            self.rows.push(PaletteRow {
                id: format!("menu:{}", m.title),
                title: m.title.clone(),
                subtitle: m.path.clone(),
                badge: "Menu".into(),
                accessory: m.shortcut.clone(),
                payload: RowPayload::Menu(m.clone()),
            });
        }
    }

    fn rebuild_quick_ai(&mut self, q: &str) {
        if let Some(ref ans) = self.last_ai_response {
            self.preview = Some(PreviewCard {
                heading: "AI Response".into(),
                body: ans.clone(),
                left_chip: self.settings.ai.default_model.clone(),
                right_chip: "WinHTTP".into(),
            });
        }
        let prompt = if q.is_empty() {
            "Ask a question and press Enter..."
        } else {
            q
        };
        self.rows.push(PaletteRow {
            id: "ai:ask".into(),
            title: format!("Ask {}: {prompt}", self.settings.ai.default_model),
            subtitle: format!("Endpoint: {}", self.settings.ai.default_endpoint),
            badge: "AI".into(),
            accessory: "Send".into(),
            payload: RowPayload::AiPrompt {
                prompt: q.to_string(),
            },
        });
    }

    fn rebuild_snippets(&mut self, q: &str) {
        for s in &self.snippets {
            if !q.is_empty()
                && fuzzy_match(q, &s.name).is_none()
                && s.keyword.as_deref().is_none_or(|k| fuzzy_match(q, k).is_none())
            {
                continue;
            }
            self.rows.push(PaletteRow {
                id: format!("snip:{}", s.id),
                title: s.name.clone(),
                subtitle: s.text.replace('\n', " "),
                badge: "Snippet".into(),
                accessory: s.keyword.clone().unwrap_or_else(|| "Copy".into()),
                payload: RowPayload::Snippet(s.clone()),
            });
        }
    }

    fn rebuild_meetings(&mut self, q: &str) {
        for ev in &self.cached_meetings {
            if !q.is_empty() && fuzzy_match(q, &ev.title).is_none() {
                continue;
            }
            self.rows.push(PaletteRow {
                id: format!("meet:{}", ev.title),
                title: ev.title.clone(),
                subtitle: if ev.location.is_empty() {
                    ev.start_text.clone()
                } else {
                    format!("{} | {}", ev.start_text, ev.location)
                },
                badge: "Calendar".into(),
                accessory: if ev.meeting_url.is_some() { "Join" } else { "View" }.into(),
                payload: RowPayload::Meeting(ev.clone()),
            });
        }
    }

    pub fn execute_selected(&mut self, inject_into_foreground: bool) -> ActionOutcome {
        let Some(row) = self.rows.get(self.selected_idx).cloned() else {
            return ActionOutcome::None;
        };
        let now_secs = Utc::now().timestamp() as f64;
        self.ranking
            .record_visit(&row.id, Some(&self.query), now_secs);
        self.save_ranking();

        match row.payload {
            RowPayload::Calc(calc) => {
                let _ = set_clipboard_text(&calc.copy_text);
                self.calc_history.push(calc.clone());
                if self.calc_history.len() > 100 {
                    let drop_n = self.calc_history.len() - 100;
                    self.calc_history.drain(0..drop_n);
                }
                let stored: Vec<StoredCalcEntry> = self.calc_history.iter().map(Into::into).collect();
                save_json(&self.data_dir.join("calc_history.json"), &stored);
                ActionOutcome::Hud(SystemActionFeedback::Message(format!(
                    "Copied {}",
                    calc.display
                )))
            }
            RowPayload::Entry(entry) => self.execute_entry(&entry, inject_into_foreground),
            RowPayload::Clipboard(item) => {
                if let Some(txt) = item.text.as_deref() {
                    let _ = set_clipboard_text(txt);
                    ActionOutcome::Hud(SystemActionFeedback::Message("Copied from History".into()))
                } else {
                    ActionOutcome::None
                }
            }
            RowPayload::File(file) => {
                let _ = reveal_in_explorer(&file.path);
                ActionOutcome::HideAndStatus(file.path)
            }
            RowPayload::Emoji { glyph, name } => {
                let _ = set_clipboard_text(&glyph);
                ActionOutcome::Hud(SystemActionFeedback::Message(format!(
                    "Copied {glyph} {name}"
                )))
            }
            RowPayload::Dict(entry) => {
                let _ = set_clipboard_text(&entry.definition);
                ActionOutcome::Hud(SystemActionFeedback::Message(format!(
                    "Copied definition of {}",
                    entry.word
                )))
            }
            RowPayload::Window(win) => {
                let _ = focus_window(win.hwnd);
                ActionOutcome::HideAndStatus(win.title)
            }
            RowPayload::Menu(menu) => {
                if let Some(hwnd) = self.last_frontmost_hwnd {
                    let _ = invoke_menu_item_by_title(hwnd, &menu.title);
                }
                ActionOutcome::HideAndStatus(menu.title)
            }
            RowPayload::Snippet(snip) => {
                let expanded = expand_snippet(
                    &snip,
                    &self.snippets,
                    &ExpansionContext::default(),
                    &HashMap::new(),
                );
                if inject_into_foreground {
                    inject_text(&expanded.text, 0, expanded.cursor_offset_from_end);
                } else {
                    let _ = set_clipboard_text(&expanded.text);
                }
                ActionOutcome::Hud(SystemActionFeedback::Message(format!(
                    "Expanded {}",
                    snip.name
                )))
            }
            RowPayload::Quicklink(ql) => {
                let home = std::env::var("USERPROFILE").unwrap_or_default();
                if let Ok(target) = ql.resolve_target(&HashMap::new(), &home, &ExpansionContext::default()) {
                    let _ = launch_target(&target, None);
                    ActionOutcome::HideAndStatus(target)
                } else {
                    ActionOutcome::None
                }
            }
            RowPayload::Meeting(ev) => {
                if let Some(url) = ev.meeting_url {
                    let _ = launch_target(&url, None);
                }
                ActionOutcome::HideAndStatus(ev.title)
            }
            RowPayload::Shell { command } => {
                if command.is_empty() {
                    return ActionOutcome::None;
                }
                match run_conpty_command(&command, None) {
                    Ok(rx) => {
                        let mut out = String::new();
                        for ev in rx {
                            match ev {
                                ShellEvent::Output(chunk) => out.push_str(&chunk),
                                ShellEvent::Finished { .. } => break,
                            }
                        }
                        let trimmed = out.trim().to_string();
                        self.last_ai_response = Some(trimmed.clone());
                        self.preview = Some(PreviewCard {
                            heading: format!("Shell: {command}"),
                            body: if trimmed.is_empty() {
                                "(completed with no output)".into()
                            } else {
                                trimmed
                            },
                            left_chip: "ConPTY".into(),
                            right_chip: "PowerShell".into(),
                        });
                        ActionOutcome::PreviewUpdated
                    }
                    Err(e) => ActionOutcome::Hud(SystemActionFeedback::Message(e)),
                }
            }
            RowPayload::AiPrompt { prompt } => {
                if prompt.is_empty() {
                    return ActionOutcome::None;
                }
                let api_key = get_secret("ai", "default").ok().flatten();
                let mut full = String::new();
                match stream_chat_completion(
                    &self.settings.ai.default_endpoint,
                    api_key.as_deref(),
                    &self.settings.ai.default_model,
                    &prompt,
                    |delta| full.push_str(delta),
                ) {
                    Ok(res) => {
                        let answer = if full.is_empty() { res } else { full };
                        self.last_ai_response = Some(answer.clone());
                        self.preview = Some(PreviewCard {
                            heading: "AI Response".into(),
                            body: answer,
                            left_chip: self.settings.ai.default_model.clone(),
                            right_chip: "WinHTTP".into(),
                        });
                        ActionOutcome::PreviewUpdated
                    }
                    Err(e) => {
                        self.preview = Some(PreviewCard {
                            heading: "AI Request Error".into(),
                            body: e,
                            left_chip: "Error".into(),
                            right_chip: "AI".into(),
                        });
                        ActionOutcome::PreviewUpdated
                    }
                }
            }
            RowPayload::InfoOnly => ActionOutcome::None,
        }
    }

    fn execute_entry(&mut self, entry: &AppEntry, inject_into_foreground: bool) -> ActionOutcome {
        match entry.id.as_str() {
            "cmd:clipboard" => {
                self.switch_mode(AppMode::Clipboard);
                ActionOutcome::SwitchMode(AppMode::Clipboard)
            }
            "cmd:emoji" => {
                self.switch_mode(AppMode::Emoji);
                ActionOutcome::SwitchMode(AppMode::Emoji)
            }
            "cmd:calculator-history" => {
                self.switch_mode(AppMode::CalculatorHistory);
                ActionOutcome::SwitchMode(AppMode::CalculatorHistory)
            }
            "cmd:file-search" => {
                self.switch_mode(AppMode::FileSearch);
                ActionOutcome::SwitchMode(AppMode::FileSearch)
            }
            "cmd:dictionary" => {
                self.switch_mode(AppMode::Dictionary);
                ActionOutcome::SwitchMode(AppMode::Dictionary)
            }
            "cmd:window-switcher" => {
                self.switch_mode(AppMode::WindowSwitcher);
                ActionOutcome::SwitchMode(AppMode::WindowSwitcher)
            }
            "cmd:menu-search" => {
                self.switch_mode(AppMode::MenuSearch);
                ActionOutcome::SwitchMode(AppMode::MenuSearch)
            }
            "cmd:quick-ai" => {
                self.switch_mode(AppMode::QuickAi);
                ActionOutcome::SwitchMode(AppMode::QuickAi)
            }
            "cmd:snippets" => {
                self.switch_mode(AppMode::Snippets);
                ActionOutcome::SwitchMode(AppMode::Snippets)
            }
            "cmd:meetings" => {
                self.switch_mode(AppMode::Meetings);
                ActionOutcome::SwitchMode(AppMode::Meetings)
            }
            "cmd:notes" => ActionOutcome::OpenNotes,
            "cmd:settings" => ActionOutcome::OpenSettings,
            "cmd:color-sampler" => ActionOutcome::OpenColorPicker,
            "cmd:refresh-apps" => {
                self.refresh_apps_and_files();
                ActionOutcome::Hud(SystemActionFeedback::Message("Indexes Refreshed".into()))
            }
            "cmd:export-backup" => {
                let path = self.data_dir.join("tinycast-backup.json");
                let bundle = TinycastBackupBundle::new(
                    Utc::now().timestamp(),
                    self.settings.clone(),
                    self.snippets.clone(),
                    self.quicklinks.clone(),
                    self.window_layouts.clone(),
                    Vec::<NoteDocument>::new(),
                    self.ranking.clone(),
                );
                save_json(&path, &bundle);
                ActionOutcome::Hud(SystemActionFeedback::Message("Backup Exported".into()))
            }
            _ => match entry.kind {
                EntryKind::SystemAction => {
                    let Some(id) = SystemActionId::all()
                        .iter()
                        .copied()
                        .find(|a| entry.target == format!("sysaction:{}", a.meta().slug))
                    else {
                        return ActionOutcome::None;
                    };
                    if let ConfirmationPolicy::Required { title, message } = id.meta().confirmation {
                        return ActionOutcome::NeedConfirm {
                            title: title.into(),
                            message: message.into(),
                            action_id: id,
                        };
                    }
                    match run_system_action(id, self.last_frontmost_hwnd) {
                        Ok(Some(fb)) => ActionOutcome::Hud(fb),
                        Ok(None) => ActionOutcome::HideAndStatus(entry.name.clone()),
                        Err(e) => ActionOutcome::Hud(SystemActionFeedback::Message(e)),
                    }
                }
                EntryKind::WindowCommand => {
                    let Some(cmd) = WindowCommandId::all()
                        .iter()
                        .copied()
                        .find(|c| entry.target == format!("window:{}", c.slug()))
                    else {
                        return ActionOutcome::None;
                    };
                    let cycle = self.parsed_window_cycle();
                    match execute_window_command(
                        cmd,
                        &mut self.window_memory,
                        self.settings.window_management.gap,
                        cycle,
                        self.last_frontmost_hwnd,
                    ) {
                        Ok(()) => ActionOutcome::HideAndStatus(entry.name.clone()),
                        Err(e) => ActionOutcome::Hud(SystemActionFeedback::Message(e)),
                    }
                }
                _ => {
                    let _ = inject_into_foreground;
                    let _ = launch_target(&entry.target, None);
                    ActionOutcome::HideAndStatus(entry.target.clone())
                }
            },
        }
    }

    pub fn try_expand_snippet_keyword(&self, keyword: &str) -> bool {
        let Some(snip) = self
            .snippets
            .iter()
            .find(|s| s.keyword.as_deref().is_some_and(|k| k.eq_ignore_ascii_case(keyword)))
        else {
            return false;
        };
        if tinycast_win32::uia_menu::is_focused_control_password() {
            return false;
        }
        let expanded = expand_snippet(
            snip,
            &self.snippets,
            &ExpansionContext::default(),
            &HashMap::new(),
        );
        inject_text(
            &expanded.text,
            keyword.chars().count(),
            expanded.cursor_offset_from_end,
        );
        true
    }
}

fn build_builtin_catalog() -> Vec<AppEntry> {
    let mut entries = vec![
        AppEntry {
            id: "cmd:clipboard".into(),
            name: "Clipboard History".into(),
            target: "tinycast://clipboard".into(),
            kind: EntryKind::Command,
            subtitle: Some("Browse copied text, files, images, and hex colors".into()),
            aliases: vec!["cb".into(), "paste".into()],
        },
        AppEntry {
            id: "cmd:emoji".into(),
            name: "Emoji & Symbols".into(),
            target: "tinycast://emoji".into(),
            kind: EntryKind::Command,
            subtitle: Some("Search 2,136 emoji & Unicode symbols".into()),
            aliases: vec!["em".into(), "reaction".into()],
        },
        AppEntry {
            id: "cmd:calculator-history".into(),
            name: "Calculator History".into(),
            target: "tinycast://calc".into(),
            kind: EntryKind::Command,
            subtitle: Some("Recent calculations & unit conversions".into()),
            aliases: vec!["calc".into()],
        },
        AppEntry {
            id: "cmd:file-search".into(),
            name: "Search Files".into(),
            target: "tinycast://files".into(),
            kind: EntryKind::Command,
            subtitle: Some("Search Desktop, Documents, Downloads & custom scopes".into()),
            aliases: vec!["find".into(), "files".into()],
        },
        AppEntry {
            id: "cmd:dictionary".into(),
            name: "Dictionary".into(),
            target: "tinycast://dictionary".into(),
            kind: EntryKind::Command,
            subtitle: Some("Offline SQLite word definitions & synonyms".into()),
            aliases: vec!["define".into(), "thesaurus".into()],
        },
        AppEntry {
            id: "cmd:window-switcher".into(),
            name: "Switch Windows".into(),
            target: "tinycast://windows".into(),
            kind: EntryKind::Command,
            subtitle: Some("Jump to any visible top-level window".into()),
            aliases: vec!["win".into()],
        },
        AppEntry {
            id: "cmd:menu-search".into(),
            name: "Search Menu Items".into(),
            target: "tinycast://menus".into(),
            kind: EntryKind::Command,
            subtitle: Some("UI Automation menu commands for the active window".into()),
            aliases: vec!["menu".into()],
        },
        AppEntry {
            id: "cmd:quick-ai".into(),
            name: "Ask AI / Quick AI".into(),
            target: "tinycast://ai".into(),
            kind: EntryKind::Command,
            subtitle: Some("Stream OpenAI-compatible chat via WinHTTP".into()),
            aliases: vec!["chat".into(), "llm".into()],
        },
        AppEntry {
            id: "cmd:snippets".into(),
            name: "Snippets".into(),
            target: "tinycast://snippets".into(),
            kind: EntryKind::Command,
            subtitle: Some("Expand templates with {date}, {clipboard}, {cursor}".into()),
            aliases: vec!["snip".into()],
        },
        AppEntry {
            id: "cmd:meetings".into(),
            name: "Upcoming Meetings".into(),
            target: "tinycast://meetings".into(),
            kind: EntryKind::Command,
            subtitle: Some("Windows Calendar & Zoom/Teams/Meet quick join".into()),
            aliases: vec!["cal".into(), "schedule".into()],
        },
        AppEntry {
            id: "cmd:notes".into(),
            name: "Toggle Floating Notes".into(),
            target: "tinycast://notes".into(),
            kind: EntryKind::Command,
            subtitle: Some("Non-activating scratchpad panel".into()),
            aliases: vec!["note".into(), "scratchpad".into()],
        },
        AppEntry {
            id: "cmd:color-sampler".into(),
            name: "Color Sampler (Eyedropper)".into(),
            target: "tinycast://color-picker".into(),
            kind: EntryKind::Command,
            subtitle: Some("Pick any pixel under cursor and copy hex".into()),
            aliases: vec!["color".into(), "eyedropper".into()],
        },
        AppEntry {
            id: "cmd:settings".into(),
            name: "Tinycast Settings".into(),
            target: "tinycast://settings".into(),
            kind: EntryKind::Command,
            subtitle: Some("Shortcuts, Appearance, Hyper Key, AI, Startup".into()),
            aliases: vec!["prefs".into(), "config".into()],
        },
        AppEntry {
            id: "cmd:refresh-apps".into(),
            name: "Reload Applications & Indexes".into(),
            target: "tinycast://refresh".into(),
            kind: EntryKind::Command,
            subtitle: Some("Re-scan Start Menu, UWP Store apps, and file scopes".into()),
            aliases: vec!["reindex".into()],
        },
        AppEntry {
            id: "cmd:export-backup".into(),
            name: "Export Portable Backup".into(),
            target: "tinycast://backup".into(),
            kind: EntryKind::Command,
            subtitle: Some("Write tinycast-backup.json to AppData".into()),
            aliases: vec!["backup".into()],
        },
    ];

    for sys in SystemActionId::all() {
        let meta = sys.meta();
        entries.push(AppEntry {
            id: format!("sys:{}", meta.slug),
            name: meta.name.to_string(),
            target: format!("sysaction:{}", meta.slug),
            kind: EntryKind::SystemAction,
            subtitle: Some("Windows System Action".into()),
            aliases: vec![meta.slug.replace('-', " ")],
        });
    }

    for cmd in WindowCommandId::all() {
        entries.push(AppEntry {
            id: format!("win:{}", cmd.slug()),
            name: format!("Window: {}", cmd.title()),
            target: format!("window:{}", cmd.slug()),
            kind: EntryKind::WindowCommand,
            subtitle: Some("Window Placement & Display Control".into()),
            aliases: vec![cmd.title().to_string(), cmd.slug().replace('-', " ")],
        });
    }

    entries
}

fn default_snippets() -> Vec<Snippet> {
    vec![
        Snippet::new(
            "Current ISO Date",
            "{date format=\"YYYY-MM-DD\"}",
            Some("!date".into()),
        ),
        Snippet::new(
            "Email Signature",
            "Best regards,\n{cursor}",
            Some("!sig".into()),
        ),
    ]
}

fn load_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn save_json<T: Serialize>(path: &Path, val: &T) {
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if let Ok(json) = serde_json::to_string_pretty(val) {
        let _ = std::fs::write(path, json);
    }
}

fn percent_decode(raw: &str) -> String {
    let mut bytes = Vec::with_capacity(raw.len());
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&raw[i + 1..i + 3], 16) {
                bytes.push(v);
                i += 3;
                continue;
            }
        }
        bytes.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&bytes).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_core_evaluates_math_dictionary_emoji_and_mode_switches() {
        let dir = std::env::temp_dir().join(format!("tinycast_core_app_{}", uuid::Uuid::new_v4()));
        let mut core = AppCore::open(dir.clone(), false);

        core.set_query("2 + 3 * 4");
        assert!(core.preview.as_ref().unwrap().heading == "14");
        assert!(!core.rows.is_empty());

        core.set_query("100 usd to eur");
        assert!(core.preview.as_ref().unwrap().heading.contains("92"));

        core.set_query("? ephemeral");
        assert!(core
            .rows
            .iter()
            .any(|r| r.title.to_lowercase().contains("ephemeral")));

        core.switch_mode(AppMode::Emoji);
        core.set_query("fire");
        assert!(core.rows.iter().any(|r| r.title.contains("\u{1F525}")));

        let out = core.handle_deeplink("tinycast://clipboard");
        assert!(matches!(out, ActionOutcome::SwitchMode(AppMode::Clipboard)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
