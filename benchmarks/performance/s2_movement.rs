//! Isolated local timing, with identical outputs required at each worker count.
use tetrisbot::{
    Piece,
    games::tetrio::{
        self,
        movement::{Field, Timing},
    },
};

const PIECES: [Piece; 7] = [
    Piece::I,
    Piece::O,
    Piece::T,
    Piece::J,
    Piece::L,
    Piece::S,
    Piece::Z,
];

fn main() {
    use std::time::Instant;
    use tetrio::movement::generate_batch;
    let mut seed = 6731u32;
    let mut jobs = Vec::new();
    for _ in 0..160 {
        let mut f = Field::default();
        for y in 0..8 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let row = (seed >> 12) % 1023;
            for x in 0..10 {
                f.board.0[x] |= u64::from((row >> x) & 1) << y;
            }
        }
        jobs.extend(PIECES.map(|piece| (f, piece)));
    }
    let t = Timing::default();
    let reference = generate_batch(&jobs, t, 1);
    let workers = std::thread::available_parallelism().unwrap().get().min(4);
    let mut samples = [Vec::new(), Vec::new()];
    for i in 0..7 {
        for k in [i % 2, 1 - i % 2] {
            let count = [1, workers][k];
            let start = Instant::now();
            let result = generate_batch(&jobs, t, count);
            samples[k].push(start.elapsed());
            assert_eq!(result, reference);
        }
    }
    for s in &mut samples {
        s.sort_unstable();
    }
    println!(
        "{} jobs, {} landings, median of 7: 1 worker {:?}, {} workers {:?}",
        jobs.len(),
        reference.iter().map(Vec::len).sum::<usize>(),
        samples[0][3],
        workers,
        samples[1][3]
    );
}
