# Sync, accounts and recap video

Date: 2027-01-01. Status: approved.

## Problems

1. The account list shows accounts that MetaTrader 5 no longer has.
2. OpenView is slow to follow an account switch in MetaTrader 5.
3. The recap video renders slowly. The form is hard to use.

## Causes

- `mt5/openview_mt5.py` `seen_accounts` reads "authorized on" log lines only. It ignores `has been deleted` lines.
- `accounts.dat` is encrypted. The terminal journal (`logs\YYYYMMDD.log`, UTF-16) is the only source for deletions.
- Switch delay (not proven): `mt5.shutdown()` after 0.5 s without an account, 5 s retries, and account data sent after the journal scan and symbol list.
- Render: 60 fps, 3x supersampling, x264 `medium`, JPEG files on disk, full-size blur for wide video.

## Steps

| Branch | Change |
|---|---|
| `account-cleanup` | Read deletion lines. Newest event wins. Remove deleted accounts, except the current one. Scan again when the journal changes. |
| `account-sync` | Send account, positions and orders first. Retry each 0.2-0.5 s while the terminal runs. Call `shutdown()` only as a fallback. Log the timings. |
| `order-speed` | Read and send trades first. Read them each 20 ms for 1 s after an order. Give each order to an idle sender, with one write. |
| `recap-speed` | 30 fps default with a 60 fps option. Draw at 1080x1920. Faster x264 preset. Send raw frames to ffmpeg. Blur a small copy. Use one worker pool. Filter positions before order queries. |
| `recap-form` | Three steps (Trades, Look, Details) with a fixed preview. Make video on each step. Remember the settings. |

## Decisions

- Keep all present recap features.
- The X button stays, because the journal format is not documented.

## Out of scope

New video styles, Android, release publishing.
