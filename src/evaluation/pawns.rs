use super::*;
use crate::cache::pawns::PHTable;
use crate::engine::stats::SearchStats;
use crate::state::representation::Board;
use crate::utils::assert_fast;
use crate::utils::bithelpers::BitHelpers;
use crate::utils::dev;
use std::cmp;

#[cfg(feature = "dev")]
use crate::tuning::tuner::TunerCoeff;

pub struct PawnsData {
    doubled_pawns: u8,
    isolated_pawns: u8,
    chained_pawns: u8,
    passed_pawns: u8,
    backward_pawns_open_file: u8,
    backward_pawns_closed_file: u8,
    opened_files: u8,
    pawn_shield: u8,
}

// Passed pawns become much more dangerous as they approach promotion. Keep
// this separate from the count-based pawn-structure term below so an extra
// passer remains useful while an advanced passer receives the extra urgency
// it deserves.
const PASSED_PAWN_ADVANCE_OPENING: [i16; 8] = [0, 0, 0, 2, 5, 10, 20, 42];
const PASSED_PAWN_ADVANCE_ENDING: [i16; 8] = [0, 0, 4, 10, 22, 42, 80, 0];

/// Evaluates structure of pawns on the `board` and returns score from the white color perspective (more than 0 when advantage,
/// less than 0 when disadvantage). This evaluator considers:
///  - doubled pawns
///  - isolated pawns
///  - chained pawns
///  - passed pawns
///  - backward pawns
///  - open files next to the king
///  - pawn shield next to the king
///
/// To improve performance (using the fact that structure of pawns changes relatively rare), each evaluation is saved in the pawn hashtable,
/// and used again if possible.
pub fn evaluate(board: &Board, phtable: &PHTable, stats: &mut SearchStats) -> PackedEval {
    let cached_eval = match phtable.get(board.state.pawn_hash) {
        Some(entry) => {
            dev!(stats.phtable_hits += 1);
            PackedEval::new(entry.score_opening, entry.score_ending)
        }
        None => {
            dev!(stats.phtable_misses += 1);
            let eval = evaluate_color(board, WHITE) - evaluate_color(board, BLACK);
            phtable.add(board.state.pawn_hash, eval.get_opening(), eval.get_ending());
            dev!(stats.phtable_added += 1);
            eval
        }
    };

    // A pawn hash includes pawns and kings, but not rooks or other pieces.
    // Keep piece-dependent blockading and promotion-square control out of the
    // pawn table so a rook move cannot reuse a stale passer score.
    cached_eval + evaluate_passed_pawn_blockers(board, WHITE) - evaluate_passed_pawn_blockers(board, BLACK)
}

/// Does the same thing as [evaluate], but without using pawn hashtable to save evalations.
pub fn evaluate_without_cache(board: &Board) -> PackedEval {
    evaluate_color(board, WHITE) - evaluate_color(board, BLACK) + evaluate_passed_pawn_blockers(board, WHITE) - evaluate_passed_pawn_blockers(board, BLACK)
}

/// Evaluates pawn structure on the `board` for the specified `color`.
fn evaluate_color(board: &Board, color: usize) -> PackedEval {
    assert_fast!(color < 2);

    let mut result = PackedEval::default();
    let pawns_data = get_pawns_data(board, color);

    result += params::DOUBLED_PAWN[pawns_data.doubled_pawns.min(7) as usize];
    result += params::ISOLATED_PAWN[pawns_data.isolated_pawns.min(7) as usize];
    result += params::CHAINED_PAWN[pawns_data.chained_pawns.min(7) as usize];
    result += params::PASSED_PAWN[pawns_data.passed_pawns.min(7) as usize];
    result += params::BACKWARD_PAWN_OPEN_FILE[pawns_data.backward_pawns_open_file.min(7) as usize];
    result += params::BACKWARD_PAWN_CLOSED_FILE[pawns_data.backward_pawns_closed_file.min(7) as usize];
    result += params::PAWN_SHIELD[pawns_data.pawn_shield.min(7) as usize];
    result += params::PAWN_SHIELD_OPEN_FILE[pawns_data.opened_files.min(7) as usize];
    result += evaluate_passed_pawns(board, color);

    result
}

/// Scores passed pawns by advancement, immediate blockage, pawn support, and
/// the kings' distance to the promotion square. `get_front` includes the
/// pawn's file and adjacent files, so this only scores true passed pawns.
fn evaluate_passed_pawns(board: &Board, color: usize) -> PackedEval {
    let mut result = PackedEval::default();
    let enemy_pawns = board.pieces[color ^ 1][PAWN];
    let own_pawns = board.pieces[color][PAWN];
    let own_king = board.pieces[color][KING].bit_scan();
    let enemy_king = board.pieces[color ^ 1][KING].bit_scan();
    let mut pawns = own_pawns;

    while pawns != 0 {
        let square_bb = pawns.get_lsb();
        let square = square_bb.bit_scan();
        pawns = pawns.pop_lsb();

        if (patterns::get_front(color, square) & enemy_pawns) != 0 {
            continue;
        }

        let relative_rank = (if color == WHITE { (square / 8) + 1 } else { 8 - (square / 8) }).min(7);
        let mut opening = PASSED_PAWN_ADVANCE_OPENING[relative_rank];
        let mut ending = PASSED_PAWN_ADVANCE_ENDING[relative_rank];

        if (board.pawn_attacks[color] & square_bb) != 0 {
            opening += 2;
            ending += 5;
        }

        let promotion_square = if color == WHITE { square % 8 + 56 } else { square % 8 };
        let own_king_distance = king_distance(own_king, promotion_square);
        let enemy_king_distance = king_distance(enemy_king, promotion_square);
        ending += ((enemy_king_distance - own_king_distance) * 4).clamp(-16, 16);

        result += PackedEval::new(opening, ending);
    }

    result
}

/// Applies blockading penalties that depend on the locations of non-pawn
/// pieces. These cannot be stored under the pawn hash because rook and minor
/// piece moves do not change that hash.
fn evaluate_passed_pawn_blockers(board: &Board, color: usize) -> PackedEval {
    let mut result = PackedEval::default();
    let enemy_pawns = board.pieces[color ^ 1][PAWN];
    let own_pawns = board.pieces[color][PAWN];
    let occupancy = board.occupancy[WHITE] | board.occupancy[BLACK];
    let mut pawns = own_pawns;

    while pawns != 0 {
        let square_bb = pawns.get_lsb();
        let square = square_bb.bit_scan();
        pawns = pawns.pop_lsb();

        if (patterns::get_front(color, square) & enemy_pawns) != 0 {
            continue;
        }

        let relative_rank = (if color == WHITE { (square / 8) + 1 } else { 8 - (square / 8) }).min(7);
        let advancement_opening = PASSED_PAWN_ADVANCE_OPENING[relative_rank];
        let advancement_ending = PASSED_PAWN_ADVANCE_ENDING[relative_rank];
        let forward_square = if color == WHITE { square.checked_add(8) } else { square.checked_sub(8) };
        let forward_blocked = forward_square.is_some_and(|forward_square| occupancy & (1u64 << forward_square) != 0);

        let promotion_square = if color == WHITE { square % 8 + 56 } else { square % 8 };
        let promotion_square_occupied = occupancy & (1u64 << promotion_square) != 0;
        let promotion_square_attacked = board.is_square_attacked(color, promotion_square);
        let promotion_square_supported = !promotion_square_occupied && board.is_square_attacked(color ^ 1, promotion_square);

        // A defended promotion square makes a passer much harder to stop.
        // Conversely, occupying it cancels the advancement bonus; a nearer
        // blocker or enemy control reduces the bonus without erasing it.
        let reduction = if promotion_square_occupied {
            100
        } else if forward_blocked {
            50
        } else if promotion_square_attacked {
            35
        } else {
            0
        };
        if promotion_square_supported {
            result += PackedEval::new(advancement_opening / 3, advancement_ending / 2);
        }
        result -= PackedEval::new(advancement_opening * reduction / 100, advancement_ending * reduction / 100);
    }

    result
}

/// Chebyshev distance, matching king moves on a chessboard.
fn king_distance(from: usize, to: usize) -> i16 {
    let file_distance = ((from % 8) as i16 - (to % 8) as i16).abs();
    let rank_distance = ((from / 8) as i16 - (to / 8) as i16).abs();
    file_distance.max(rank_distance)
}

/// Gets all pawn features on `board` for `color`.
fn get_pawns_data(board: &Board, color: usize) -> PawnsData {
    assert_fast!(color < 2);

    let mut doubled_pawns = 0;
    let mut isolated_pawns = 0;
    let mut chained_pawns = 0;
    let mut passed_pawns = 0;
    let mut backward_pawns_open_file = 0;
    let mut backward_pawns_closed_file = 0;
    let mut pawn_shield = 0;
    let mut opened_files = 0;

    for file in ALL_FILES {
        let pawns_on_file = patterns::get_file(file) & board.pieces[color][PAWN];
        if pawns_on_file != 0 {
            let pawns_on_file_count = pawns_on_file.bit_count() as u8;

            if pawns_on_file_count > 1 {
                doubled_pawns += pawns_on_file_count - 1;
            }

            if (patterns::get_rail(file) & board.pieces[color][PAWN]) == 0 {
                isolated_pawns += 1;
            }
        }
    }

    let mut pawns_bb = board.pieces[color][PAWN];
    while pawns_bb != 0 {
        let square_bb = pawns_bb.get_lsb();
        let square = square_bb.bit_scan();
        pawns_bb = pawns_bb.pop_lsb();

        chained_pawns += ((patterns::get_front(color ^ 1, square) & patterns::get_diagonals(square) & board.pieces[color][PAWN]) != 0) as u8;
        passed_pawns += ((patterns::get_front(color, square) & board.pieces[color ^ 1][PAWN]) == 0) as u8;

        let offset = if color == WHITE { 8 } else { -8 };
        let stop_square_bb = if color == WHITE { square_bb << 8 } else { square_bb >> 8 };
        let front = patterns::get_front(color, square) & !patterns::get_file(square);
        let front_backward = patterns::get_front(color ^ 1, (square as i8 + offset) as usize) & !patterns::get_file((square as i8 + offset) as usize);

        let not_isolated = (front & board.pieces[color][PAWN]) != 0;
        let no_pawns_behind = (front_backward & board.pieces[color][PAWN]) == 0;
        let stop_square_attacked = (stop_square_bb & board.pawn_attacks[color ^ 1]) != 0;
        let open_file = (patterns::get_file(square) & board.pieces[color ^ 1][PAWN]) == 0;

        if not_isolated && no_pawns_behind && stop_square_attacked {
            if open_file {
                backward_pawns_open_file += 1;
            } else {
                backward_pawns_closed_file += 1;
            }
        }
    }

    let king_bb = board.pieces[color][KING];
    let king_square = king_bb.bit_scan();
    let king_square_file = (king_square & 7) as i8;
    pawn_shield = (patterns::get_box(king_square) & board.pieces[color][PAWN]).bit_count() as u8;

    for file in cmp::max(0, king_square_file - 1)..=(cmp::min(7, king_square_file + 1)) {
        if (patterns::get_file(file as usize) & board.pieces[color][PAWN]) == 0 {
            opened_files += 1;
        }
    }

    PawnsData { doubled_pawns, isolated_pawns, chained_pawns, passed_pawns, backward_pawns_open_file, backward_pawns_closed_file, pawn_shield, opened_files }
}

/// Gets coefficients of pawn structure for `board` and inserts them into `coeffs`. Similarly, their indices (starting from `index`) are inserted into `indices`.
#[cfg(feature = "dev")]
pub fn get_coeffs(board: &Board, index: &mut u16, coeffs: &mut Vec<TunerCoeff>, indices: &mut Vec<u16>) {
    let white_pawns_data = get_pawns_data(board, WHITE);
    let black_pawns_data = get_pawns_data(board, BLACK);

    get_array_coeffs(white_pawns_data.doubled_pawns, black_pawns_data.doubled_pawns, 8, index, coeffs, indices);
    get_array_coeffs(white_pawns_data.isolated_pawns, black_pawns_data.isolated_pawns, 8, index, coeffs, indices);
    get_array_coeffs(white_pawns_data.chained_pawns, black_pawns_data.chained_pawns, 8, index, coeffs, indices);
    get_array_coeffs(white_pawns_data.passed_pawns, black_pawns_data.passed_pawns, 8, index, coeffs, indices);
    get_array_coeffs(white_pawns_data.backward_pawns_open_file, black_pawns_data.backward_pawns_open_file, 8, index, coeffs, indices);
    get_array_coeffs(white_pawns_data.backward_pawns_closed_file, black_pawns_data.backward_pawns_closed_file, 8, index, coeffs, indices);
    get_array_coeffs(white_pawns_data.pawn_shield, black_pawns_data.pawn_shield, 8, index, coeffs, indices);
    get_array_coeffs(white_pawns_data.opened_files, black_pawns_data.opened_files, 8, index, coeffs, indices);
}
