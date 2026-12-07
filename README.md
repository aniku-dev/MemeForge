# MemeForge chess engine

MemeForge is a Windows UCI engine built on the Rust chess engine Inanis 1.6.0, with an added modular opening book. Inanis is licensed under GPL-3.0; its license and source attribution are included here. The engine uses a classical handcrafted evaluation and search, with no NNUE network.

## Use in a chess GUI

Add MemeForge.exe as a UCI engine. Keep the book folder beside the executable.

The opening book is enabled by default. UCI options include UseBook, BookPath, Karpov Black, Hash, Threads, Move Overhead, and MultiPV. With Karpov Black enabled (the default), Black uses the solid `Karpov`-labelled book module and receives a small positional preference for space-taking Black pawns, locked central pawns when Black has pawn pressure near White’s king, and blockading advanced White passers. The style bonus is small, so material and forcing tactics remain dominant. Disable Karpov Black to return to the original evaluation and the offbeat Black book modules. Set UseBook to false to disable the book. Setting BookPath reloads the book.

## Edit the opening book

The book folder has separate text modules for the Alien Gambit, other offbeat openings, and the Karpov-style Black repertoire. The Halloween Gambit line in meme_white.txt is commented out by default because it sacrifices a knight against accurate defense; uncomment it to restore it. Add another .txt file there to create a module. The engine loads all .txt files from the configured book directory at startup. For the Karpov Black option, label each line with a name beginning `Karpov`; those lines are selected only for Black while the option is enabled.

Each non-comment line uses this format:

    weight | move1 move2 move3 ... | opening name

Write moves in coordinate UCI notation from the normal starting position, for example e2e4 c7c6 d2d4. Promotions use e7e8q. Use # for comments. Higher weights make a matching continuation more likely. Invalid or illegal lines are skipped. FEN-started games do not use the opening book. Restart the engine or set BookPath again after editing files.

## Evaluation updates

The evaluation now gives passed pawns more credit as they approach promotion, accounts for immediate blockage, pawn support, and king distance to the promotion square, and recognizes advanced pawn storms near the opposing king. Piece-dependent blockades and control of promotion squares are evaluated outside the pawn hash cache, so rook moves cannot leave stale passed-pawn scores. Passed-pawn pushes are also protected from late-move pruning and reduction, and a defended promotion square receives extra value. Search now prioritizes moves that rescue attacked, under-defended non-pawn pieces and skips selective pruning while resolving those threats. Search applies a small draw bias at repetition and the fifty-move rule: it avoids those draws when ahead and accepts them more readily when behind. The Karpov Black profile also rewards a locked central structure and black-piece blockades of advanced White passers by at most 36 centipawns. These style terms are intentionally modest; their playing-strength effect still needs match testing.

## Build from source

Install stable Rust, open a terminal in this folder, and run:

    cargo build --release

The standalone binary is written to target/release/memeforge.exe. On Windows, build.bat also copies it to MemeForge.exe in this folder. The project includes the Inanis source, its common crate, Cargo.lock, and the upstream GPL-3.0 license.

## Engine strength

The upstream Inanis README reports an estimated 3100 Elo for version 1.6.0, based on its own testing; ratings vary with hardware, time control, and rating pool. That estimate is not a guarantee that this modified build will consistently beat Stockfish 11, and I have not run a rating match. Your Stockfish 11 matches will be the useful strength measure for your setup.

Upstream source and its reported features: https://github.com/Tearth/Inanis
