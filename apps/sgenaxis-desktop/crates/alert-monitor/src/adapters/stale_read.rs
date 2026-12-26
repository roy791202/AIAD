//! While the board in the project folder is out of date, judge the one of `main` on GitHub
//! instead (PD-ALERT-STALE-READ-01, 03 §3.4). It is copied to a file of the monitor's own
//! and only read there; what would be marked goes to another file. The board, the folder
//! and the time of the last successful check stay as they are.
use crate::adapters::baseline::{Baseline, SinceBaseline};
use crate::adapters::config::{replace_file, ConfigFile, Mode};
use crate::adapters::git_guard::{Git, BOARD, REMOTE_MAIN};
use crate::adapters::marks::{MarkedBoard, Memory, WriteClock};
use crate::adapters::observe::ObservedBoard;
use crate::adapters::runner::{message, Files, Outside};
use crate::adapters::state::MemoryState;
use crate::adapters::tick_scheduled::ScheduledTick;
use crate::app::run_tick::{CardIssue, TickOutcome};
use crate::core::verdict::{Light, Verdict};
use crate::ports::{BoardReadPort, CardView, PortError};
use std::rc::Rc;

/// What was judged and what came of it.
pub(super) struct MainJudged {
    /// The commit of `main` whose board was judged.
    pub commit: String,
    pub outcome: TickOutcome,
}

const UNUSABLE_BOARD: &str = "the board of main on GitHub could not be used";

/// The commit `main` of GitHub is at, and its board. What git prints is only taken if it
/// is complete: as long as git says the board is.
fn board_of_main(git: &Git) -> Option<(String, String)> {
    let ask = |args: &[&str]| {
        let done = git.run(args).ok()?;
        (done.code == Some(0)).then_some(done.out)
    };
    let main = format!("{REMOTE_MAIN}^{{commit}}");
    let commit = ask(&["rev-parse", "--verify", "-q", &main])?;
    let commit = commit.trim().to_string();
    // Of that commit: `main` may move meanwhile.
    let board = format!("{commit}:{BOARD}");
    let size = ask(&["cat-file", "-s", &board])?;
    let text = ask(&["cat-file", "blob", &board])?;
    (size.trim().parse() == Ok(text.len())).then_some((commit, text))
}

/// Judges the board of `main`. The error is fixed text, why nothing was judged; `say` gets
/// what the Owner can use to find out more.
pub(super) fn judge_main<O: Outside>(
    files: &Files,
    config: &ConfigFile,
    (baseline, memory): (Baseline, Memory),
    token: Option<String>,
    git: &Git,
    outside: &O,
    say: &mut dyn FnMut(String),
) -> Result<MainJudged, &'static str> {
    let (commit, text) = board_of_main(git).ok_or(UNUSABLE_BOARD)?;
    replace_file(&files.main_board, &text).map_err(|e| {
        say(format!(
            "failed: main-board.json cannot be written: {:?}",
            e.kind()
        ));
        "main-board.json, the copy of the board of main, could not be written"
    })?;
    let mut failed = |e: &PortError, reason| {
        say(format!("failed: {}", message(e)));
        reason
    };
    let clock = outside.clock();
    let board = outside.board(&files.main_board, clock.clone());
    let cards = board.cards().map_err(|e| failed(&e, UNUSABLE_BOARD))?;
    let observed = ObservedBoard::new(board, &files.main_observed, clock.clone());
    let mut outcome = ScheduledTick::new()
        .run(
            &SinceBaseline::new(observed.clone(), baseline.clone()),
            &mut observed.clone(),
            &*clock,
            config,
            &outside.github(config.repo(), token),
            // The board in the folder was not checked, so this is no successful check of it.
            &mut MemoryState::default(),
        )
        .map_err(|e| failed(&e, "the board of main could not be checked"))?;
    if let Some(e) = &outcome.failure {
        return Err(failed(e, "main-observed.json could not be read or updated"));
    }
    if config.mode() == Mode::Write {
        let now = clock.now_rfc3339();
        remember(files, &cards, &outcome, (&baseline, memory), &now, outside)
            .map_err(|e| failed(&e, "marks.json could not be written"))?;
    }
    let nameless = cards.iter().enumerate().filter_map(|(i, card)| {
        let is_unusable = card.id.is_empty() || card.status.is_empty();
        is_unusable.then(|| CardIssue {
            card_id: match card.id.as_str() {
                "" => format!("item {}", i + 1),
                id => id.into(),
            },
            message: "it has no id or no status".into(),
        })
    });
    outcome.skipped.extend(nameless);
    Ok(MainJudged { commit, outcome })
}

/// Notes in `marks.json` since when cards are Red, by the rules for the board in the
/// folder: the cards this check found Red are shown to them as Red cards. Nothing is noted
/// as written, because nothing was.
fn remember<O: Outside>(
    files: &Files,
    cards: &[CardView],
    outcome: &TickOutcome,
    (baseline, memory): (&Baseline, Memory),
    now: &str,
    outside: &O,
) -> Result<(), PortError> {
    let is_red = |id: &str| {
        outcome.verdicts.verdicts.iter().any(
            |v| matches!(v, Verdict::SetLight { card_id, light: Light::Red, .. } if card_id == id),
        )
    };
    let mut cards = cards.to_vec();
    for card in cards.iter_mut().filter(|c| is_red(&c.id)) {
        card.light = "Red".into();
    }
    let clock = Rc::new(WriteClock::new(outside.clock()));
    let marked = MarkedBoard::new(Cards(cards), &files.main_board, clock, memory);
    marked.cards()?;
    marked.review(outcome, baseline, now)
}

struct Cards(Vec<CardView>);
impl BoardReadPort for Cards {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        Ok(self.0.clone())
    }
}
