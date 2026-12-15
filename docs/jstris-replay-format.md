# Jstris replay format (single-player, pentomino excluded)

Source: deobfuscated Jstris client bundle (`/replay/data` consumer), checked against replay 106002929 (Ultra, format v3.3).

## 1. Envelope

`GET /replay/data?id=<id>&type=0` returns JSON:

```json
{ "c": { ...config... }, "d": "<base64 payload>" }
```

`c.v` selects the decoder:

| `c.v` | Format               | Payload `d`                                |
| ----- | -------------------- | ------------------------------------------ |
| 1     | legacy action list   | LZ-String (URI-component) JSON, not base64 |
| 2     | plain action list    | JSON array `r.a` (not decoded here)        |
| 3–3.x | v3 action log        | base64 bitstream (section 3)               |
| >= 4  | Replay2 frame stream | base64 bitstream (section 4)               |

Config fields (all versions seen): `v`, `softDropId`, `gameStart`, `gameEnd` (epoch ms), `seed` (piece seed string), `m`, `bs`, `se`, `das`, `r`. Optional: `arr`, `rnd`, `bbs`, `bp`, `mClr`, `map`.

- `m` packs the mode: `pmode = (m & 0xFFFF0000) >> 16`, `subMode = m & 0xFFFF`.
- Observed: `m = 327681` gives `pmode = 5`, `subMode = 1`.

## 2. Base64 and bit order (all versions)

The client's `_base64ToArrayBuffer` reverses each 4-byte group, then reads it as a little-endian `Uint32Array`. The net effect: **the bitstream is the base64-decoded bytes in order, most significant bit first.** Plain MSB-first bit reading.

## 3. v3 action log (`c.v` = 3 to 3.x)

A flat sequence of records, each:

```
delta   : 12 bits  time delta within current 4094-tick window
action  : 4 bits   (index into table below)
[params]           (depends on action)
```

- Time: `t = wrap * 4094 + delta`. `wrap` increments whenever `delta` is less than the previous `delta`. Unit is ms since game start (sample ends at 119,608 vs a 119,996 ms game).
- End sentinel: `delta == 4095`.

Action table:

| id  | name                | params                      |
| --- | ------------------- | --------------------------- |
| 0   | MOVE_LEFT           | none                        |
| 1   | MOVE_RIGHT          | none                        |
| 2   | DAS_LEFT            | none                        |
| 3   | DAS_RIGHT           | none                        |
| 4   | ROTATE_LEFT (CCW)   | none                        |
| 5   | ROTATE_RIGHT (CW)   | none                        |
| 6   | ROTATE_180          | none                        |
| 7   | HARD_DROP           | none                        |
| 8   | SOFT_DROP_BEGIN_END | none                        |
| 9   | GRAVITY_STEP        | none                        |
| 10  | HOLD_BLOCK          | none                        |
| 11  | GARBAGE_ADD         | 5 bits column, 4 bits count |
| 12  | SGARBAGE_ADD        | (not decoded by client)     |
| 13  | REDBAR_SET          | 5 bits                      |
| 14  | ARR_MOVE            | 1 bit                       |
| 15  | AUX                 | 4 bits sub-id, then below   |

AUX sub-ids:

| id  | name             | params                                                                                      |
| --- | ---------------- | ------------------------------------------------------------------------------------------- |
| 0   | AFK              | 16 bits gap; advances the clock by the gap (`prev += g % 4094`, wraps, `wrap += g // 4094`) |
| 1   | BLOCK_SET        | 1 bit, 4 bits                                                                               |
| 2   | MOVE_TO          | 4 bits (x + 3), 5 bits (y + 12)                                                             |
| 3   | RANDOMIZER       | 1 bit, 5 bits                                                                               |
| 4   | MATRIX_MOD       | 4 bits, 5 bits                                                                              |
| 5   | WIDE_GARBAGE_ADD | 5, 4, 3, 1 bits                                                                             |

**Important:** v3 stores inputs only, not the board. To draw the board, you must simulate the game: piece spawn, gravity, lock delay, line clears, garbage, and the randomizer. The `actions` list gives input timing; the rules come from the client.

Randomizer (from the bundle): `c.v` != 1 uses `alea(seed)` (a seeded PRNG; **its source is external to this bundle**, so I haven't verified its output). Default `rnd = 0` maps to a 7-bag (`Bag`, `RNG() * remaining`, pick, refill when empty). Other values: 1 = 14-bag, 2 = classic, 3 = one-block, etc.

Mode `pmode` (from the bundle):

| pmode  | meaning (confirmed or observed)                                                 |
| ------ | ------------------------------------------------------------------------------- |
| 1      | Sprint-style; `subMode` gives goal lines 40 / 20 / 100 / 1000 for 1 / 2 / 3 / 4 |
| 3      | Lines-goal mode; `subMode` 1 / 2 / 3 gives 10 / 18 / 100                        |
| 5      | Ultra: 120 s timer (**confirmed** by the sample)                                |
| 6      | Map/puzzle mode; uses `r.map`                                                   |
| 2, 100 | Not identified in this pass                                                     |

## 4. Replay2 frame stream (`c.v` >= 4)

A sequence of frames, each:

```
frame_type : 1 bit   0 = FULL, 1 = DIFF
timestamp  : FULL -> 32 bits absolute ms
             DIFF -> variable delta from previous timestamp:
                 '1' + 6 bits  (delta < 64)
                 '01' + 9 bits (delta < 512)
                 '00' + 15 bits
properties : repeated { 4-bit id, payload }, ended by id 15
end marker : 4 bits = 15 (after properties, the 15 that ended them is consumed here)
```

Property ids and payloads:

| id  | name                | payload                                                                                             |
| --- | ------------------- | --------------------------------------------------------------------------------------------------- |
| 0   | MATRIX              | 20 rows x 10 cols of 4-bit cells (full board)                                                       |
| 1   | MATRIX_CHANGE       | 8-bit count, then (8-bit index, 4-bit blockId) each                                                 |
| 2   | MATRIX_BITMASK      | 25 bytes of mask (200 cells), then 4 bits per set bit                                               |
| 3   | CURRENT_BLOCK       | block (see below)                                                                                   |
| 4   | CURRENT_BLOCK_STATE | 3-bit delta; 7 = absolute 16-bit state, else relative move                                          |
| 5   | HOLD_BLOCK          | block, or empty (4-bit 15 / 8-bit 255)                                                              |
| 6   | QUEUE               | 4-bit count, then blocks                                                                            |
| 7   | QUEUE_SHIFT         | block                                                                                               |
| 8   | RULESET             | 4-bit count of entries: 0 ghost(1 bit), 1 skin id(1+15 bits), 2 skin string, 3 showPreviews(4 bits) |
| 9   | SOUND_EFFECT        | 1 bit: 1 = string follows (8-bit length + bytes), else 15-bit index                                 |
| 10  | CAPTION_CHANGE      | 4-bit count; each: 4-bit position, 8-bit length, text                                               |
| 11  | SCORE               | 4-bit count; each: 4-bit event id, 5-bit count if id is 0 or 13                                     |
| 12  | RED_BAR             | 5 bits                                                                                              |
| 15  | end of properties   |                                                                                                     |

Block encoding: `1` + 8-bit blockset + 8-bit type, or `0` + 4-bit type (blockset 0).

Position encoding: 16-bit state = `(x+3) | (y+12) << 4 | rotation << 9`. Deltas: 0 left, 1 right, 2 down, 3 CW, 4 CCW, 5 180. Position is x in 0..9, y in 0..19, rotation 0..3.

Replay2 files include full board snapshots, so board reconstruction is direct. No game simulation is needed.

## 5. What's verified

- v3 decoding of replay 106002929 (Ultra, v3.3): 3,069 actions, ends at 119,608 ms. The Ultra mode matches `pmode 5` and the 120 s timer.
- Replay2 decoding is ported but not tested on a real v4 sample; the sample here is v3.3.

## 6. Open items

- The `alea` PRNG source (external library), needed to reproduce piece order from `seed`.
- Exact identities of `pmode` 2 and 100.
- v1 and v2 formats (LZ-String JSON), not implemented.
- Pentomino mode, ignored by design.