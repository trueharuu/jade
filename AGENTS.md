# Agent rules

These rules apply to all code, comments, docs and prose in this repository.

## Commits

- Never PUBLISH a commit. Never add yourself as a co-author. There shall be no outbound pushes to origin.
- When asked, propose a commit message in Conventional Commits form: `type(scope): summary`.
- Types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `chore`.
- Scopes are crate names without the `jade_` prefix, for example `perf(movegen): ...`.

## Code

Priorities, in this order: performance, conciseness, clarity. Follow this order when they conflict.

- Do not optimize an insignificant operation at the cost of major complexity.
- Every abstraction must justify itself. Do not add one for style.
- Stay in scope. Make no unrelated changes. Keep diffs small.
- Follow the conventions in the codebase. Consistency is more important than personal style.
- Leave touched code better than you found it. Do not do a large cleanup inside a small change.
- Do not add dead code, unused dependencies, needless clones, allocations or conversions.
- Do not add a trait or generic parameter for one implementation.
- Use the type system for invariants. Use enums and exhaustive matches.
- Keep implementation details private. Use specific, domain names.
- Do not use `.unwrap()` or `.expect()` on paths that can fail. An `.expect()` message states the invariant.
- Use `unsafe` only when necessary. Each `unsafe` block has a safety comment.
- Prefer the standard library. Add a crate only when it removes real work.

## Performance

- Movegen speed is the goal of this repository. Measure before and after each `perf` change.
- Do not claim a speed-up without benchmark numbers from the same machine.
- Keep the hot path free of allocation, branches on data that a const can decide, and per-cell loops.
- The CPU movegen is the reference. Every other backend must give the same placements as the CPU movegen.

## Large changes

For a large, risky or architectural change, write a plan in `docs/` before you change code.

- The plan has: objective, current behaviour, proposed behaviour, design, alternatives, risks, tests and steps.
- Another developer must be able to implement it without reading your mind.
- If the design changes during work, update the plan first.

## Comments and docs

- Default to no comments. Comment only to give a reason, an invariant, an external constraint or a performance decision.
- Write comments as short engineering notes. One sentence or a phrase.
- Do not narrate code, label steps, add banners or summarise functions.
- A comment must never contradict the code. Remove comments that a change makes wrong.
- Use `///` for public API contracts only. Use `# Safety` and `# Panics` only when they carry information.
- Write docs only for a real purpose. Describe actual behaviour and known limits.

## Writing style

All prose follows ASD-STE100 (Simplified Technical English). This includes comments, docs, and error messages. The voice is that of the `wirelyre/tetra-tools` repository: plain, terse, precise and informal.

- One topic per sentence. Descriptive sentences have 25 words or fewer. Instructions have 20 words or fewer.
- Use the active voice and simple tenses.
- Use one word for one meaning, as the glossary gives.
- Write instructions in the imperative.
- Noun clusters have three words or fewer.
- Sentence fragments are fine in comments.
- Keep facts, assumptions and recommendations separate. Do not state a guess as a fact.
- Do not make mundane code sound impressive. Do not try to sound clever.
- Cut filler: simply, just, actually, really, basically, essentially, notably, ensures, allows, "in order to", "it is important to note", "at its core".
- Use British spelling in prose. Identifiers are code.

Write less. Mean what you write.

## Glossary

Use Jstris terms first, then the Hard Drop wiki terms.

| Term | Meaning | Do not use |
|------|---------|------------|
| piece | a tetromino | mino, tetromino |
| placement | where and how a piece locks | drop, move |
| kick | an offset that a rotation tests | |
| tetris | a four-line clear | quad |
| T-spin, mini | as the scope doc defines them | tspin |
| B2B | back-to-back | |
| perfect clear (PC) | a clear that leaves only full rows | all clear |
| mode | 4-line or 6-line board height | |

Add a term when you first need it.

## Tests

- Test behaviour and invariants. Keep tests deterministic.
- Never weaken or delete a test to make a change pass.

## Checks

Run these before you say that work is complete:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --all-features`
- `cargo test --workspace`

If you could not run a check, say so and give the reason. Never claim a check that you did not run.

## Restrictions

- Never run `python`. Use the edit tool to change files.
