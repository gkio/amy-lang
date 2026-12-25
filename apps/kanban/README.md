# Kanban

A board for people and agents. There are no accounts: the address has a key in it, and whoever has the address can use the board.

- **People** open it in a browser: drag cards, click one to change it, or type the key at `/`.
- **Agents** get the same address. `curl ADDRESS` tells them how to use it and shows all cards.
- **NEW** is on each card that was added or copied, until somebody opens it.

It is one program of 350 KB that needs 3 MB of memory, and the board is one JSON file with a second one for the latest changes.

## Use without a browser

| | |
| --- | --- |
| `curl $BOARD` | help, and all cards as text |
| `curl $BOARD/cards` | all cards as JSON. With `?version=N` of the last answer, it is 204 if nothing changed |
| `curl $BOARD/add -d column=todo -d by=bot --data-urlencode 'title=Fix the login'` | adds a card |
| `curl $BOARD/move -d id=3 -d column=doing` | moves it to the end of a column; `-d before=5` puts it above card 5 |
| `curl $BOARD/copy -d id=3 -d column=todo` | copies it |
| `curl $BOARD/edit -d id=3 -d new=1 --data-urlencode 'text=Details'` | changes only the fields that are sent |
| `curl $BOARD/seen -d id=3` | takes NEW away; without `id`, from all |
| `curl $BOARD/delete -d id=3` | deletes it, and answers with what it was |

The same works as a plain address, `$BOARD/move?id=3&column=doing`, for agents that can only open links. The columns are `todo`,
`doing`, `review`, `github` for what goes on in an issue, and `done`.

## Run

```sh
amy build main.amy -o kanban
mkdir board && LC_ALL=C tr -dc A-Za-z0-9 < /dev/urandom | head -c 30 > board/key
./kanban board 8080                  # http://127.0.0.1:8080/KEY
./kanban board 8080 0.0.0.0          # also from other computers
```

On a server with systemd, copy the program to `/usr/local/bin/amy-kanban`, the key to `/var/lib/private/amy-kanban/key`, and
[`kanban.service`](kanban.service) to `/etc/systemd/system`. Then `systemctl enable --now kanban`.

**There is no HTTPS.** Whoever can listen on the way sees the key and the cards. Put a server with HTTPS in front if that matters.
To lock everybody out, write another key into the file and restart.

## Files

- `board.json` has the whole board, and `board.lines` one line for each change since that was written. The first change after a start, and one
  about every 10,000 moves, writes the whole board and empties the lines. **They belong together:** copy both for a backup.
- **If the program stops at any moment,** no change that was answered is lost, and none is done twice.
- **If the power fails,** the changes of about the last second can be lost, and nothing older, as far as the disk has what it says it has.
- An older version of this program does not know the lines. Before you go back to one, start this one and change something once: then all is in `board.json`.
