# Tic-tac-toe in Katakage

Type `katakage://tictactoe` in the address bar and press Enter. It opens an internal browser page, not a website or a downloaded document. You play X; Katakage replies as O. Choose an empty square, or choose **New game** to start over. Other tabs do not share the current board. Closing a tab discards its round. Reopening the browser can restore the game address, but not the moves or an old offline notice. Starting a new game changes which equally strong reply it prefers: playing the center again can lead to a different corner, without making the bot weaker.

Use the arrow keys to move around the board, then Enter or Space to play. Tab moves focus to **New game**. The highlights identify the winning squares; the result also appears as text. Assistive technology can identify the winning squares and the last reply without relying on color.

The opponent evaluates the remaining legal positions, so it blocks forks as well as immediate wins. It prefers a quick win if one is available; perfect play by both sides is a draw. The board and opponent do not use a network, clock, account or external service.

## Automatic entry when disconnected

Only an explicit external HTTP(S) address entered in the ordinary browser address bar can trigger the offline entry. The browser asks the operating system for its existing state; it does not try the address, ping a server, resolve a hostname or save the attempted web address. A missing file, a local address, an unsupported link, or a separately saved local app will not trigger the game.

On Windows the browser accepts only the system's explicit **no connectivity** answer. On Linux and macOS it recognizes a loopback-only system or the absence of an enabled non-loopback interface. An active interface alone does not establish internet access. Captive portals, local-only access, permission failures and ambiguous answers don't automatically open the game. Use the internal address whenever you want to play. This feature does not enable public web browsing.

## Reproduce the checks

- `cargo test --locked --offline --lib tictactoe -- --nocapture` checks all human continuations against the supplied opponent and independently compares its moves with a second implementation over all legal positions.
- `katakage-desktop --game-smoke OUT` runs the browser's compiled game screen using a private software window.
- `katakage-desktop --native-game-window-smoke OUT` intentionally opens its own visible test window; the hosted native checks use it to inspect the two drawn marks, resize the window and restart. Do not confuse these own-window frames with a full-desktop capture.
- The desktop unit suite separately tests the positive route using a simulated OS answer. That tests navigation, badge and history only, never actual connectivity.
- `katakage-desktop --offline-game-smoke OUT` enters a local missing file, an illustrative web address, and the actual internal URL through the address field. It reports distinctly whether the real system reported offline or only the negative branch was checked. To require the former, append `--require-offline`: a connected or uncertain status fails rather than being presented as an offline result.

No one needs to disconnect an in-use computer for these tests. A CI check may use an already-permitted, private network namespace for the test process only; where that is not available, it is explicitly skipped.
