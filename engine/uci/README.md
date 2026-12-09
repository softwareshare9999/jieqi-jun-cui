# jieqi-uci

The Jieqi engines behind the protocol Xiangqi GUIs speak, so that JieqiBox and Pengfei Chess can run Jieqifish and JieqiZero.

Jieqifish and JieqiZero speak [JEP](../../standard/spec/07-engine-protocol.md): JSON objects, one per line, with the view the engine plays from, expected scores and the identity every reveal turned out to be. The GUIs speak UCI: `uci`, `position fen ... moves ...`, `go`, and `info depth ... score cp ... pv ...` back. This program sits between the two. It starts one of the engines as it is, translates what the GUI sends into JEP messages, and translates the answers back, so neither the engine nor the GUI is changed.

```bash
cargo build --release -p jieqi-uci      # target/release/jieqi-uci(.exe)
```

## Using it

Put `jieqi-uci` beside the engine it should start — `jieqifish.exe` and `jieqifish.jnn`, or `jieqizero.exe` and `jieqizero.jzn` — and point the GUI at `jieqi-uci.exe`. Options:

| | |
|---|---|
| `--engine FILE` | Start that engine instead of the one found beside the program (`jieqifish` first, else `jieqizero`) |
| `--pf` | Answer `uciok pf` instead of `uciok`, as Pengfei Chess's own engines do |

`JIEQI_ENGINE` names an engine too. The engine loads its network exactly as it always does: the file beside its own program, or the one `JIEQI_NET` names, or the one the GUI sets with `setoption name net value FILE`.

**JieqiBox.** Menu → Engines → Browse… and choose `jieqi-uci.exe`. JieqiBox starts an engine with arguments, so a second engine can be added as `jieqi-uci.exe --engine C:\path\to\jieqizero.exe`, or the bridge can be copied into a folder of its own beside that engine. The GUI reports the network under the engine's name; that line comes from the engine itself, so it is green when the network beside the program is the one loaded.

**Pengfei Chess.** Add `jieqi-uci.exe` as the engine, with `--pf` if the program requires `uciok pf`. Pengfei's jieqi build starts its bundled `ACE_JieQi_64.exe` from `App\Engine`; if it will not take another program, copy the bridge into that folder under that name, with `jieqifish.exe` and `jieqifish.jnn` beside it, and give it `--pf`.

**JieqiArena.** JieqiArena plays the match itself and is loaded by JieqiBox as an engine, so give it the bridge as one of its engines: `Engine1Path` = `jieqi-uci.exe`, `Engine1Options` = `name Threads value 1 name Hash value 256`, and the other engine's path and options beside them. Two things about it are worth knowing:

- It hides information the way a player's view does: when the opponent captures a face-down piece, the identity letter is stripped from the move it sends (JieqiArena's `src/game.cpp`). JEP needs `:?` there, so the bridge follows the moves on a board of its own to know a face-down piece was taken. Without that, the engine would refuse the position and the match would count a loss, not a weak move.
- It sends `go wtime/btime/winc/binc`, `go movetime` or `go nodes`, all of which are translated. With each engine on one thread, leave `Concurrency` at 2; with more threads per engine, set it to 1 so that the games are not sharing the same cores. `SearchMode` `nodes` makes a comparison independent of the hardware.

Its `Threads` and `Hash` are the engines' `threads` and `hash_mb`; the bridge maps them, and accepts `name threads value 1 name hash_mb value 256` just as well.

## What is translated

| The GUI | The engine |
|---|---|
| `uci`, `isready` | The engine's JEP `hello`, whose options become UCI `option` lines; `readyok` at once |
| `ucinewgame` | `newgame` with the ruleset `jieqi` |
| `position fen FEN [moves ...]` | `position` with the board as JPS, the side to move as the view, and the moves as outcome codes |
| `setoption name net value FILE` | `option`, so the GUI can switch networks |
| `setoption name Threads value N` / `name Hash value N` | The engines' `threads` and `hash_mb` |
| `go movetime/depth/nodes/wtime/btime/winc/binc/infinite` | `go` with `limits`, `clock` or `infinite` |
| `stop` | `stop` |
| `info depth ... score cp ... pv ...` | The engine's `info`: `ev` becomes `400·ln(ev/(1−ev))` centipawns, `kill` becomes `score mate`, and the line is sent as `pv` |
| `bestmove` | The engine's `move`, without what it revealed |

### Positions

The GUIs write the board with the letters of Xiangqi programs — `KABNRCP` for Red, lowercase for Black, `X`/`x` for a face-down piece — and put the side, the remaining identities and the two counters in their own order. JPS writes the same board with `GAEHRCS`, and its pools are exactly what a GUI's inventory holds, so the bridge maps one to the other letter by letter and reads the fields by their shape. All three layouts found in these GUIs are read: `board side pool captured pool hm fm` (JieqiBox's new format), `board side pool - - hm fm` (Pengfei, and JieqiBox's engine FEN), `board pool side - - hm fm` (JieqiBox's old format), and a plain JPS.

### Moves

A GUI move is four points followed by the identity letters of a reveal and of a capture, in the case of the piece's side: `h2e2C`, `b7b0cH`. JEP writes the same move as `h2e2=C` and `b7b0=C:H`. The bridge maps the letters (`N`→`H` horse, `B`→`E` elephant, `P`→`S` soldier, `K`→`G` general) and writes `:?` for a face-down piece the engine's side did not capture, since only the capturer is told what it was. Engine moves go back as four points; the GUI itself decides what the engine's own face-down piece turns out to be, as it must.

## What is approximate

- **Pools.** A GUI's inventory is taken as the pools. JieqiBox sends the identities still face down and, in a second field, those captured face down, and both go in, so the side to move's pool is exact. Pengfei Chess sends one inventory, which is read as the pieces still face down; identities captured face down that the side was never told about are then missing, which leaves that pool a little small and the engine's reveal odds a little sharp. In neither case does the engine learn an identity its side does not know.
- **Repetition.** JieqiBox sends the FEN of the last reveal and the moves since then, not the whole game, so the engine's repetition history begins there.
- **`searchmoves`** is accepted and ignored: JEP has no way to restrict the moves searched.
- **Pondering** is not implemented; `ponder` and `ponderhit` are ignored.
- **PV lines** are cut to four points a move, since the GUIs read identity letters in their own spelling.

## Tests

```bash
cargo test -p jieqi-uci
```

The unit tests read every position layout these GUIs write, convert moves to and from outcome codes, and check the score scale against the numbers spec 7 prints.
