# Memory summary

A summary of the assistant's project memory, for a new session on another machine.
The source files are in `/home/mina/.claude/projects/-home-mina-git-jade/memory/`.

## User

- Write the user's name as lowercase `mina`, in prose, replies, docs and comments.

## Perft baseline

Queue `TIJLOSZ`, empty board, from `crates/jade_nav/src/bin/perft.rs`. Counts must match exactly.

| Height | Mode     | Count       | Nodes       | Time    | Nodes/s |
| ------ | -------- | ----------- | ----------- | ------- | ------- |
| 4      | serial   | 1,750,926   | 4,197,364   | 0.769s  | 5.459M  |
| 4      | parallel | 1,750,926   | 4,197,364   | 0.228s  | 18.399M |
| 6      | serial   | 376,113,263 | 426,527,558 | 46.651s | 9.143M  |
| 6      | parallel | 376,113,263 | 426,527,558 | 13.400s | 31.831M |

Goal: 100M nodes/s single-threaded. H=6 serial was about 7x short of it at the last measurement.

The last measurement is stale. It was taken at commit `616af70`:
- H=6 serial median 13.9M nodes/s, parallel 31.2M, on the run machine. Runs spread from 10.1M to 14.3M.
- `placements` instruction counts: H=6 8,394,476; H=4 7,501,780.

Current HEAD counts (iai-callgrind, `placements`): H=4 7,361,842; H=6 8,157,334.

Wall-clock timings vary by about 30%. Repeat a run before calling a change a gain. For small changes, compare instruction counts.

## Why these rules matter

- The user wants movegen speed. Every speed claim needs same-machine numbers.
- Counts must not change. The CPU movegen is the reference.
