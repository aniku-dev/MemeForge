use crate::state::movescan::Move;
use crate::state::representation::Board;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone)]
struct BookLine {
    moves: Vec<String>,
    weight: u32,
    label: String,
}

#[derive(Clone, Default)]
pub struct OpeningBook {
    lines: Vec<BookLine>,
}

impl OpeningBook {
    pub fn load(path: &Path) -> Self {
        let mut lines = Vec::new();
        for file in book_files(path) {
            let Ok(contents) = fs::read_to_string(&file) else {
                continue;
            };
            let fallback_label = file.file_stem().and_then(|name| name.to_str()).unwrap_or("opening").replace('_', " ");
            for raw_line in contents.lines() {
                let line = raw_line.split('#').next().unwrap_or("").trim();
                if line.is_empty() {
                    continue;
                }
                let fields = line.split('|').map(str::trim).collect::<Vec<_>>();
                let (weight, moves_text, label) = match fields.as_slice() {
                    [moves] => (1, *moves, fallback_label.as_str()),
                    [weight, moves] => (weight.parse::<u32>().unwrap_or(1).max(1), *moves, fallback_label.as_str()),
                    [weight, moves, label, ..] => {
                        (weight.parse::<u32>().unwrap_or(1).max(1), *moves, if label.is_empty() { fallback_label.as_str() } else { label })
                    }
                    _ => continue,
                };

                let mut board = Board::new_initial_position();
                let mut parsed = Vec::new();
                let mut valid = true;
                for token in moves_text.split_whitespace() {
                    let Ok(mv) = Move::from_long_notation(token, &board) else {
                        valid = false;
                        break;
                    };
                    board.make_move(mv);
                    parsed.push(mv.to_long_notation());
                }
                if valid && !parsed.is_empty() {
                    lines.push(BookLine { moves: parsed, weight, label: label.to_string() });
                }
            }
        }
        Self { lines }
    }

    /// Chooses only among lines whose labels start with `label_prefix`.
    pub fn choose_label_prefix(&self, history: &[String], board: &Board, label_prefix: &str) -> Option<(Move, String)> {
        self.choose_matching(history, board, Some(label_prefix), None)
    }

    /// Chooses from lines whose labels do not start with `label_prefix`.
    pub fn choose_without_label_prefix(&self, history: &[String], board: &Board, label_prefix: &str) -> Option<(Move, String)> {
        self.choose_matching(history, board, None, Some(label_prefix))
    }

    fn choose_matching(&self, history: &[String], board: &Board, label_prefix: Option<&str>, excluded_label_prefix: Option<&str>) -> Option<(Move, String)> {
        let mut candidates: Vec<(Move, u64, String)> = Vec::new();
        for line in &self.lines {
            if label_prefix.is_some_and(|prefix| !line.label.starts_with(prefix)) || excluded_label_prefix.is_some_and(|prefix| line.label.starts_with(prefix))
            {
                continue;
            }
            if line.moves.len() <= history.len() || &line.moves[..history.len()] != history {
                continue;
            }
            let Ok(mv) = Move::from_long_notation(&line.moves[history.len()], board) else {
                continue;
            };
            if let Some(existing) = candidates.iter_mut().find(|(candidate, _, _)| *candidate == mv) {
                existing.1 = existing.1.saturating_add(line.weight as u64);
            } else {
                candidates.push((mv, line.weight as u64, line.label.clone()));
            }
        }
        let total = candidates.iter().map(|(_, weight, _)| *weight).sum::<u64>();
        if total == 0 {
            return None;
        }

        let time_seed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
        let mut random = mix64(board.state.hash ^ time_seed ^ history.len() as u64) % total;
        for (mv, weight, label) in candidates {
            if random < weight {
                return Some((mv, label));
            }
            random -= weight;
        }
        None
    }
}

fn book_files(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut files = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|file| file.is_file() && file.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("txt")))
        .collect::<Vec<_>>();
    files.sort();
    files
}

fn mix64(mut value: u64) -> u64 {
    value ^= value >> 30;
    value = value.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}
