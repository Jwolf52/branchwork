//! Obsidian-compatible vault scanning, discovery, cross-map link resolution,
//! and backlinks indexing.

use std::path::{Component, Path, PathBuf};

use crate::io::{markdown, Format};
use crate::model::{Topic, TopicId};

const MAX_SCAN_DEPTH: usize = 20;

/// An Obsidian vault discovered from `~/.config/obsidian/obsidian.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObsidianVault {
    pub name: String,
    pub path: PathBuf,
    pub open: bool,
}

/// One node in the hierarchical vault file tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultEntry {
    Folder { name: String, path: PathBuf, children: Vec<VaultEntry> },
    File { name: String, display_name: String, path: PathBuf, format: Format },
}

/// Flattened reference to a single map file inside a vault (for Quick Switcher,
/// link resolution, and map pickers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultFileRef {
    pub path: PathBuf,
    pub display_name: String,
    /// Forward-slash path relative to the vault root (e.g. `"Projects/Roadmap.md"`).
    pub rel_path: String,
    /// Relative path without `.md` extension (for `.md` files), else `rel_path`.
    pub rel_stem: String,
    pub format: Format,
}

/// Scanned directory tree of an Obsidian vault or workspace folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultTree {
    pub root: PathBuf,
    pub name: String,
    pub entries: Vec<VaultEntry>,
}

/// What a topic link resolves to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    ExternalUrl(String),
    InMapHeading(String),
    MapFile { path: PathBuf, heading: Option<String>, exists: bool },
}

/// Another map in the vault that links to the currently open map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backlink {
    pub source: PathBuf,
    pub display_name: String,
    pub rel_path: String,
    pub count: usize,
}

fn is_map_format(fmt: Format) -> bool {
    !matches!(fmt, Format::Svg | Format::Png | Format::Pdf)
}

/// Strips a trailing `.md` / `.markdown` suffix (case-insensitive).
fn strip_md_ext(s: &str) -> &str {
    for ext in [".md", ".MD", ".markdown", ".MARKDOWN"] {
        if let Some(stripped) = s.strip_suffix(ext) {
            return stripped;
        }
    }
    s
}

/// True for web/app URLs that should be opened externally rather than as a map file.
pub fn is_external_url(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("obsidian://")
}

fn display_name_for(name: &str, format: Format) -> String {
    if format == Format::Markdown {
        Path::new(name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(name)
            .to_string()
    } else {
        name.to_string()
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn slash_rel(path: &Path, root: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

impl VaultTree {
    /// Scans `root` recursively, hiding dotfiles/folders (`.obsidian`, `.git`,
    /// `.trash`, etc.) and sorting folders before files alphabetically.
    pub fn scan(root: &Path) -> Self {
        let root = root.to_path_buf();
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| root.display().to_string());
        let entries = scan_dir(&root, 0);
        Self { root, name, entries }
    }

    /// Flat list of all map files in the vault, in tree order.
    pub fn all_files(&self) -> Vec<VaultFileRef> {
        fn go(entries: &[VaultEntry], root: &Path, out: &mut Vec<VaultFileRef>) {
            for e in entries {
                match e {
                    VaultEntry::Folder { children, .. } => go(children, root, out),
                    VaultEntry::File { display_name, path, format, .. } => {
                        let rel_path = slash_rel(path, root);
                        let rel_stem = if *format == Format::Markdown {
                            strip_md_ext(&rel_path).to_string()
                        } else {
                            rel_path.clone()
                        };
                        out.push(VaultFileRef {
                            path: path.clone(),
                            display_name: display_name.clone(),
                            rel_path,
                            rel_stem,
                            format: *format,
                        });
                    }
                }
            }
        }
        let mut out = Vec::new();
        go(&self.entries, &self.root, &mut out);
        out
    }

    /// Computes Obsidian's shortest unambiguous wikilink (`[[Name]]` or
    /// `[[folder/Name]]`) for a file in this vault.
    pub fn wikilink_for(&self, file: &Path) -> String {
        let all = self.all_files();
        wikilink_for_file(file, Some(&self.root), &all)
    }
}

fn scan_dir(dir: &Path, depth: usize) -> Vec<VaultEntry> {
    if depth >= MAX_SCAN_DEPTH {
        return Vec::new();
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut folders = Vec::new();
    let mut files = Vec::new();

    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        let is_dir = ft.is_dir() || (ft.is_symlink() && path.is_dir());
        if is_dir {
            let children = scan_dir(&path, depth + 1);
            folders.push(VaultEntry::Folder { name, path, children });
        } else if let Some(format) = Format::from_path(&path).filter(|&f| is_map_format(f)) {
            let display_name = display_name_for(&name, format);
            files.push(VaultEntry::File { name, display_name, path, format });
        }
    }

    folders.sort_by_key(|a| entry_name(a).to_lowercase());
    files.sort_by_key(|a| entry_name(a).to_lowercase());
    folders.extend(files);
    folders
}

fn entry_name(e: &VaultEntry) -> &str {
    match e {
        VaultEntry::Folder { name, .. } | VaultEntry::File { name, .. } => name,
    }
}

/// Computes an Obsidian-style shortest wikilink target (`[[Target]]` or
/// `[[sub/Target]]`) for `file`.
pub fn wikilink_for_file(file: &Path, vault_root: Option<&Path>, all_files: &[VaultFileRef]) -> String {
    let fmt = Format::from_path(file).unwrap_or(Format::Markdown);
    let fname = file.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let short = display_name_for(&fname, fmt);
    if let Some(root) = vault_root {
        let matching_short = all_files
            .iter()
            .filter(|f| f.display_name.eq_ignore_ascii_case(&short))
            .count();
        if matching_short <= 1 {
            return format!("[[{short}]]");
        }
        let rel = slash_rel(file, root);
        let rel_stem = if fmt == Format::Markdown { strip_md_ext(&rel) } else { &rel };
        return format!("[[{rel_stem}]]");
    }
    format!("[[{short}]]")
}

/// Discovers configured Obsidian vaults from Obsidian's `obsidian.json`.
pub fn discover_obsidian_vaults() -> Vec<ObsidianVault> {
    let config_path = if cfg!(windows) {
        std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("obsidian").join("obsidian.json"))
    } else if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        Some(PathBuf::from(xdg).join("obsidian").join("obsidian.json"))
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("obsidian").join("obsidian.json"))
    };
    let Some(path) = config_path else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    parse_obsidian_json(&text)
}

pub fn parse_obsidian_json(src: &str) -> Vec<ObsidianVault> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(src) else { return Vec::new() };
    let Some(map) = val.get("vaults").and_then(|v| v.as_object()) else { return Vec::new() };
    let mut rows: Vec<(bool, u64, ObsidianVault)> = Vec::new();
    for v in map.values() {
        let Some(p_str) = v.get("path").and_then(|s| s.as_str()) else { continue };
        let path = PathBuf::from(p_str);
        if !path.is_dir() {
            continue;
        }
        let open = v.get("open").and_then(|b| b.as_bool()).unwrap_or(false);
        let ts = v.get("ts").and_then(|t| t.as_u64()).unwrap_or(0);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| p_str.to_string());
        rows.push((open, ts, ObsidianVault { name, path, open }));
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    rows.into_iter().map(|(_, _, v)| v).collect()
}

/// Walks ancestors of `file` looking for a `.obsidian` directory.
pub fn find_enclosing_vault(file: &Path) -> Option<PathBuf> {
    let mut cur = if file.is_dir() { Some(file) } else { file.parent() };
    while let Some(dir) = cur {
        if dir.join(".obsidian").is_dir() {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn with_md_if_no_ext(p: &Path) -> PathBuf {
    if p.extension().is_some() {
        p.to_path_buf()
    } else {
        let mut s = p.as_os_str().to_os_string();
        s.push(".md");
        PathBuf::from(s)
    }
}

/// Checks `cand` and (if extensionless) `cand.md`, returning the first existing file.
fn probe_existing_file(cand: &Path) -> Option<PathBuf> {
    let norm = normalize_path(cand);
    if norm.is_file() {
        return Some(norm);
    }
    let with_md = with_md_if_no_ext(&norm);
    with_md.is_file().then_some(with_md)
}

/// Resolves an Obsidian wikilink (`[[Target]]`, `[[folder/Target#Heading|Alias]]`),
/// Markdown relative path (`other.md`, `sub/My%20Map.md#Topic`), or external URL.
pub fn resolve_link(
    raw: &str,
    current_file: Option<&Path>,
    vault_root: Option<&Path>,
    all_files: &[VaultFileRef],
) -> Option<LinkTarget> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if is_external_url(raw) {
        return Some(LinkTarget::ExternalUrl(raw.to_string()));
    }

    let is_wikilink = raw.starts_with("[[") && raw.ends_with("]]");
    let inner = if is_wikilink {
        let inner = &raw[2..raw.len() - 2];
        inner.split('|').next().unwrap_or("").trim().to_string()
    } else {
        percent_decode(raw)
    };

    let (target_part, heading) = match inner.split_once('#') {
        Some((t, h)) => (t.trim(), (!h.trim().is_empty()).then(|| h.trim().to_string())),
        None => (inner.trim(), None),
    };

    if target_part.is_empty() {
        return heading.map(LinkTarget::InMapHeading);
    }

    let rel_path = Path::new(target_part);

    // Absolute path on disk.
    if rel_path.is_absolute() {
        return Some(match probe_existing_file(rel_path) {
            Some(path) => LinkTarget::MapFile { path, heading, exists: true },
            None => LinkTarget::MapFile { path: with_md_if_no_ext(&normalize_path(rel_path)), heading, exists: false },
        });
    }

    // 1. Relative to current file's directory, then 2. relative to vault root.
    for dir in [current_file.and_then(Path::parent), vault_root].into_iter().flatten() {
        if let Some(path) = probe_existing_file(&dir.join(rel_path)) {
            return Some(LinkTarget::MapFile { path, heading, exists: true });
        }
    }

    // 3. Vault-wide Obsidian shortest-path match (by relative path stem or filename stem).
    let query_norm = target_part.replace('\\', "/");
    let query_no_md = strip_md_ext(&query_norm);

    if !all_files.is_empty() {
        // Exact relative stem or relative path match.
        if let Some(hit) = all_files.iter().find(|f| {
            f.rel_stem.eq_ignore_ascii_case(query_no_md) || f.rel_path.eq_ignore_ascii_case(&query_norm)
        }) {
            return Some(LinkTarget::MapFile { path: hit.path.clone(), heading, exists: true });
        }
        // Suffix / filename stem match, preferring the shortest relative path (Obsidian's rule).
        let mut matches: Vec<&VaultFileRef> = all_files
            .iter()
            .filter(|f| {
                f.display_name.eq_ignore_ascii_case(query_no_md)
                    || f.path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case(&query_norm))
                    || f.rel_stem
                        .to_ascii_lowercase()
                        .ends_with(&format!("/{}", query_no_md.to_ascii_lowercase()))
            })
            .collect();
        matches.sort_by_key(|f| f.rel_path.len());
        if let Some(hit) = matches.first() {
            return Some(LinkTarget::MapFile { path: hit.path.clone(), heading, exists: true });
        }
    }

    // 4. Not found yet: propose creation path (current folder if available, else vault root).
    let base_dir = current_file
        .and_then(Path::parent)
        .or(vault_root)
        .map(Path::to_path_buf)?;
    let proposed = with_md_if_no_ext(&normalize_path(&base_dir.join(rel_path)));
    Some(LinkTarget::MapFile { path: proposed, heading, exists: false })
}

/// Scans `.md` files in the vault and returns every map that links to `target`.
pub fn find_backlinks(target: &Path, vault_root: &Path, all_files: &[VaultFileRef]) -> Vec<Backlink> {
    const MAX_BACKLINK_FILE_BYTES: u64 = 10 * 1024 * 1024;
    let target_norm = normalize_path(target);
    let target_canon = std::fs::canonicalize(target).ok();
    let same_file = |p: &Path| {
        let n = normalize_path(p);
        n == target_norm || target_canon.as_ref().is_some_and(|c| std::fs::canonicalize(p).ok().as_ref() == Some(c))
    };

    let mut out = Vec::new();
    for f in all_files {
        if f.format != Format::Markdown || same_file(&f.path) {
            continue;
        }
        if std::fs::metadata(&f.path).is_ok_and(|m| m.len() > MAX_BACKLINK_FILE_BYTES) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f.path) else { continue };
        let count = markdown::extract_inline_links(&text)
            .into_iter()
            .filter(|link| {
                matches!(
                    resolve_link(&link.target, Some(&f.path), Some(vault_root), all_files),
                    Some(LinkTarget::MapFile { path, exists: true, .. }) if same_file(&path)
                )
            })
            .count();
        if count > 0 {
            out.push(Backlink {
                source: f.path.clone(),
                display_name: f.display_name.clone(),
                rel_path: f.rel_path.clone(),
                count,
            });
        }
    }
    out.sort_by_key(|a| a.display_name.to_lowercase());
    out
}

/// Finds a topic matching `heading` (case-insensitive exact match first, then
/// substring match), used when following `[[Map#Heading]]` or `[[#Heading]]`.
pub fn find_topic_by_title(root: &Topic, heading: &str) -> Option<TopicId> {
    let q = heading.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let mut exact = None;
    let mut partial = None;
    root.walk(0, &mut |t, _| {
        let title = t.title.trim().to_lowercase();
        if exact.is_none() && title == q {
            exact = Some(t.id.clone());
        } else if partial.is_none() && title.contains(&q) {
            partial = Some(t.id.clone());
        }
    });
    exact.or(partial)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bw-vault-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".obsidian")).unwrap();
        std::fs::create_dir_all(dir.join("Projects/Deep")).unwrap();
        std::fs::create_dir_all(dir.join("Notes")).unwrap();
        std::fs::write(dir.join(".obsidian/app.json"), "{}").unwrap();
        std::fs::write(dir.join("Index.md"), "# Index\n\n## [[Roadmap]]\n\n## [[Notes/Ideas]]\n").unwrap();
        std::fs::write(dir.join("Projects/Roadmap.md"), "# Roadmap\n\n## Milestones\n\nSee [Index](../Index.md).\n")
            .unwrap();
        std::fs::write(dir.join("Projects/Deep/Spec.md"), "# Spec\n\nLinks to [[Roadmap#Milestones]].\n").unwrap();
        std::fs::write(dir.join("Notes/Ideas.md"), "# Ideas\n").unwrap();
        std::fs::write(dir.join("Notes/Legacy.xmind"), b"dummy").unwrap();
        dir
    }

    #[test]
    fn scans_vault_like_obsidian() {
        let dir = temp_vault("scan");
        let tree = VaultTree::scan(&dir);
        // .obsidian is hidden; folders come before files alphabetically.
        assert_eq!(tree.entries.len(), 3);
        assert!(matches!(&tree.entries[0], VaultEntry::Folder { name, .. } if name == "Notes"));
        assert!(matches!(&tree.entries[1], VaultEntry::Folder { name, .. } if name == "Projects"));
        assert!(matches!(
            &tree.entries[2],
            VaultEntry::File { display_name, format: Format::Markdown, .. } if display_name == "Index"
        ));
        let files = tree.all_files();
        assert_eq!(files.len(), 5);
        assert!(files.iter().any(|f| f.display_name == "Legacy.xmind"));
        assert_eq!(find_enclosing_vault(&dir.join("Projects/Roadmap.md")), Some(dir.clone()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_wikilinks_markdown_links_headings_and_missing() {
        let dir = temp_vault("resolve");
        let tree = VaultTree::scan(&dir);
        let files = tree.all_files();
        let index = dir.join("Index.md");
        let roadmap = dir.join("Projects/Roadmap.md");

        // Shortest-path wikilink anywhere in vault.
        assert_eq!(
            resolve_link("[[Roadmap#Milestones]]", Some(&index), Some(&dir), &files),
            Some(LinkTarget::MapFile {
                path: roadmap.clone(),
                heading: Some("Milestones".into()),
                exists: true
            })
        );
        // Relative Markdown link.
        assert_eq!(
            resolve_link("../Index.md", Some(&roadmap), Some(&dir), &files),
            Some(LinkTarget::MapFile { path: index.clone(), heading: None, exists: true })
        );
        // In-map heading link.
        assert_eq!(
            resolve_link("[[#Milestones]]", Some(&roadmap), Some(&dir), &files),
            Some(LinkTarget::InMapHeading("Milestones".into()))
        );
        // External URL.
        assert_eq!(
            resolve_link("https://example.com/a", Some(&index), Some(&dir), &files),
            Some(LinkTarget::ExternalUrl("https://example.com/a".into()))
        );
        // Missing target proposes a new .md path.
        assert_eq!(
            resolve_link("[[New Topic]]", Some(&index), Some(&dir), &files),
            Some(LinkTarget::MapFile {
                path: dir.join("New Topic.md"),
                heading: None,
                exists: false
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_backlinks_across_vault() {
        let dir = temp_vault("backlinks");
        let tree = VaultTree::scan(&dir);
        let files = tree.all_files();
        let roadmap = dir.join("Projects/Roadmap.md");
        let bl = find_backlinks(&roadmap, &dir, &files);
        let names: Vec<&str> = bl.iter().map(|b| b.display_name.as_str()).collect();
        assert_eq!(names, vec!["Index", "Spec"]);

        let index = dir.join("Index.md");
        let bl_idx = find_backlinks(&index, &dir, &files);
        assert_eq!(bl_idx.len(), 1);
        assert_eq!(bl_idx[0].display_name, "Roadmap");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_topic_by_title_exact_and_partial() {
        let root = Topic::new("Roadmap").with_children(vec![
            Topic::new("Q1 Milestones"),
            Topic::new("Milestones"),
        ]);
        let exact_id = root.children[1].id.clone();
        assert_eq!(find_topic_by_title(&root, "milestones"), Some(exact_id));
        assert_eq!(find_topic_by_title(&root, "q1"), Some(root.children[0].id.clone()));
    }
}
