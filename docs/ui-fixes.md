# Fix all audit problems, landscape Settings, second audit

## Context
The audit found 26 problems and gave 12/20. You want all of them fixed, Settings in landscape, and new UI audits by agents on different sectors with the Emil skills. The 21 skills of `emilkowalski/skills` are already installed.

This work builds on the Highlight tool (`docs/highlight-tool.md`).

## Requirements
1. Fix problems 1 to 26.
2. Settings is landscape on desktop: about 980x580, wider than high at each permitted window size. Pages at the left, cards in two columns when there is room. A phone keeps its full-screen list.
3. Audit each sector again after the fixes. Fix what the audit finds.
4. Desktop and phone layouts both work. No trading behaviour changes.

## Decisions
| Topic | Decision | Reason |
|---|---|---|
| Number format | Money becomes `10,312.90`, the same as prices | One format on one screen. **This changes how you type money.** `50.5` becomes valid. `1.000` is refused as unclear, so it can never be read as 1 when you mean 1000. |
| Moving prices | Show the real price at once. Only the colour flash moves. | A trading app must not show a price that never traded |
| Delete all drawings | Delete at once, then show "Deleted 12 drawings" with an Undo button | Faster than a question, and safe |
| Motion | Open 0.18 s, close 0.12 s, menus 0.12 s | You see these many times each day |
| Chinese text | Load the Windows font only when such text appears | A bundled font adds many MB |

## Agents, round 1: fix
Each file has one owner, so agents never write to the same file. Each agent loads the Emil skills in its row. Agents do not build, test or commit.

| Agent | Sector | Files | Problems | Skills | Difficulty | Model |
|---|---|---|---|---|---|---|
| A | Chart and drawing | `chart.rs`, `draw.rs`, `drawbar.rs` | 1 crash, 4 phone drawing bar, 7 cut Ask/Bid tags, 10 wrong "no candles" text, 19 last candle, 23 endless repaint, 26 label on price | `emil-design-eng`, `animation-performance` | Medium | Sonnet |
| B | Toolbar, lists and dialogs | `app.rs`, `dock.rs`, `phone.rs` | 2 Log on Replay, 5 phone replay bar, 11 undo for delete all, 13 small targets, 15 list alignment, 18 phone Fibonacci table, 19 watchlist, 20 Home fade, 25 slow first popup frame | `review-animations`, `fix-layout-shift` | Hard | Sonnet |
| C | Settings and shared parts | `settings.rs`, `kit.rs`, `theme.rs`, `motion.rs`, `blur.rs`, `account.rs` | Landscape Settings, 3 dead titles, 6 names and focus ring, 12 contrast, 15 button labels, 16 empty boxes, 21 motion times, 22 theme change | `emil-design-eng`, `animate` | Medium | Sonnet |
| D | Trade, Home and symbols | `trade.rs`, `home.rs`, `symbols.rs`, `core.rs`, `news_view.rs` | 8 trade panel height, 9 number format, 14 too many colours, 17 symbol names, 24 draw only visible rows | `emil-design-eng`, `break-ui` | Medium | Sonnet |

All agents use Sonnet because that is your saved rule for sub-agents. An agent that needs a change in a file of another agent reports it. I make that change.

## Steps
1. Save this plan as `docs/ui-fixes.md`. Keep a safety copy of the source.
2. Run agents A to D at the same time.
3. I review each diff, make the shared changes, and build.
4. I run the off-screen tests: all buttons on desktop and phone, random input, a new test for problem 1, pictures, transitions and speed.
5. **Round 2: audit.** The same 4 agents, read only. Each one checks a sector that it did not write, with the new pictures and the Emil skills `review-animations`, `improve-animations` and `break-ui`. I also run the impeccable, antislop and unslop checks.
6. I check each finding in the code. The owner of the file fixes the real ones. I build and test again. At most 2 loops; I list what remains.
7. Install quietly (no focus change, off the screen, then minimised). Your drawings stay.
8. Update CHANGELOG and the report with scores before and after.

## Risks
- `app.rs` is large and agent B has the most work. If B stops early, I finish its list.
- The installed app closes for about one minute in step 7.
- The PC stays in use during the work. Builds use idle priority, and the tests do not use the screen, the mouse or the graphics card.

## Out of scope
- Real orders, a public release, the Android build, new features.
- Commits: none without your yes. The full test suite and lint run one time before the PR, as in your rules.

## Verification
- Random input: 0 crashes, also at 900x560 and 360x640. A test puts the pointer on a chart narrower than 110 px.
- Button pass: Replay starts replay, settings titles open their page, and all phone bar buttons are on the screen.
- Pictures show Settings wider than high at 1440x860 and 900x560.
- Each switch and icon button has a name in the accessibility tree. Normal text has at least 4.5:1 contrast.
- Money tests cover `10,312.90`, `50.5` and the refused `1.000`.
- The empty chart no longer asks for endless frames. No speed scene is more than 10% slower than before.
- After the install, the 8 zones, the trend line and the 10 level lines are still there.
