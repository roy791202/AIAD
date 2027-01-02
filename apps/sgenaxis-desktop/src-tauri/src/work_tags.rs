//! Labels that the user gives to work items (PD-BATCH-TAGS-PERMISSION-01).
//!
//! They live as long as the program has the project open, and nothing else reads them: what an
//! item needs as evidence is kept elsewhere.

use std::collections::{BTreeMap, BTreeSet};

use crate::dto::BatchWorkTagsArgs;

const MAX_ITEMS: usize = 200;
const MAX_TAGS: usize = 20;
const MAX_CHARS: usize = 100;

#[derive(Debug, Clone, Default)]
pub struct Tags {
    pub bdd: Vec<String>,
    pub tdd: Vec<String>,
}

#[derive(Debug, Default)]
pub struct WorkTags {
    project: String,
    items: BTreeMap<String, Tags>,
}

impl WorkTags {
    /// The open project, "" for none. Another one starts without tags.
    pub fn of_project(&mut self, root: &str) {
        let root = root.trim().replace('\\', "/").to_lowercase();
        let root = root.trim_end_matches('/');
        if self.project != root {
            self.project = root.to_owned();
            self.items.clear();
        }
    }

    /// The items that the board of the project has now.
    pub fn keep(&mut self, ids: &BTreeSet<String>) {
        self.items.retain(|id, _| ids.contains(id));
    }

    pub fn get(&self, id: &str) -> Tags {
        self.items.get(id).cloned().unwrap_or_default()
    }

    /// Adds the tags to every item, or changes nothing.
    pub fn add(
        &mut self,
        known: &BTreeSet<String>,
        args: &BatchWorkTagsArgs,
    ) -> Result<(), String> {
        self.added(known, args)
            .map(|changed| self.items.extend(changed))
            .map_err(|why| format!("{why}。沒有變更任何工項。"))
    }

    fn added(
        &self,
        known: &BTreeSet<String>,
        args: &BatchWorkTagsArgs,
    ) -> Result<Vec<(String, Tags)>, String> {
        if args.bdd.is_empty() && args.tdd.is_empty() {
            return Err("至少需一個 BDD 或 TDD 標籤".into());
        }
        let ids: BTreeSet<&str> = args.work_item_ids.iter().map(|id| id.trim()).collect();
        if ids.is_empty() {
            return Err("未指定工項".into());
        }
        if ids.contains("") {
            return Err("工項編號是空白".into());
        }
        if ids.len() > MAX_ITEMS {
            let n = ids.len();
            return Err(format!("一次最多 {MAX_ITEMS} 個工項，這次有 {n} 個"));
        }
        let bdd = checked("BDD", &args.bdd)?;
        let tdd = checked("TDD", &args.tdd)?;
        ids.into_iter()
            .map(|id| {
                if !known.contains(id) {
                    return Err(format!(
                        "未知工項「{}」：這個專案的看板檔裡沒有它，只在場景裡的工項不能加標籤",
                        shown(id)
                    ));
                }
                let mut tags = self.get(id);
                join(id, "BDD", &mut tags.bdd, &bdd)?;
                join(id, "TDD", &mut tags.tdd, &tdd)?;
                Ok((id.to_owned(), tags))
            })
            .collect()
    }
}

fn join(id: &str, kind: &str, tags: &mut Vec<String>, more: &[&str]) -> Result<(), String> {
    for tag in more {
        if !tags.iter().any(|t| t == tag) {
            tags.push((*tag).to_owned());
        }
    }
    if tags.len() > MAX_TAGS {
        let (id, n) = (shown(id), tags.len());
        return Err(format!(
            "每個工項最多 {MAX_TAGS} 個 {kind} 標籤，「{id}」加上後會有 {n} 個"
        ));
    }
    Ok(())
}

fn checked<'a>(kind: &str, tags: &'a [String]) -> Result<Vec<&'a str>, String> {
    tags.iter()
        .map(|tag| {
            let tag = tag.trim();
            if tag.is_empty() {
                return Err(format!("非法{kind}標籤：有一個是空白"));
            }
            if tag.chars().count() > MAX_CHARS {
                return Err(format!(
                    "非法{kind}標籤「{}」：最多 {MAX_CHARS} 個字元",
                    shown(tag)
                ));
            }
            let allowed = |c: char| c.is_ascii_alphanumeric() || "-_/".contains(c);
            if !tag.chars().all(allowed) {
                return Err(format!(
                    "非法{kind}標籤「{}」：只能用英文字母、數字、-、_ 與 /",
                    shown(tag)
                ));
            }
            Ok(tag)
        })
        .collect()
}

/// What was entered, short and on one line.
fn shown(text: &str) -> String {
    let mut chars = text.chars().filter(|c| !c.is_control());
    let mut short: String = chars.by_ref().take(30).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
}
