# Using characters, quests and rules

[Index](README.md) · [Deutsch](../de/gemeinschaft.md)

Describes what the bot can do **today** on the development branch. Everything runs through `/westmarch` in Discord, without a website. Tested with a local imitation of Discord, not with a real server yet.

## Switching on (administrator)

All features are off after the installation. `/westmarch` → **Settings**:

1. Choose **features**: characters and XP, quests (need characters), rules.
2. Set the **moderator role** (reviews characters, maintains rules) and the **DM role** (offers quests). Administrators can always do both.
3. Choose the **channel for quest posts**. The bot needs "View Channel" and "Send Messages" there. Without a channel, quests work through the menu only.
4. Buttons below: quest rules, level costs, rewards, contents and forum.

| Setting | Meaning |
|---|---|
| Minimum number of players | For every quest. A higher value of the quest wins; the DM does not count. |
| Check minimum/maximum level | Switched separately. Only enabled checks count; limits are inclusive. |
| Give places automatically | In order of application at the deadline, moving up after withdrawals. Otherwise the DM chooses. |
| Time zone | For times people type. Discord shows everyone their own local time. |
| Level costs | Start value plus increase per level, and exceptions like `3=14, 4=12`. The complete table is shown afterwards. |
| Rewards | XP per quest and per hour, separately for players and DM. Percent by difficulty, e.g. `hard=150`. Only the result is rounded down. |
| Allowed/blocked contents | Marks entries in the review report. Blocked wins. Nothing is ever rejected automatically. |

## Characters and level-ups

- Create one from a D&D Beyond link (character set to "Public" there), an uploaded JSON file, or by hand. Moderators see all imported entries and approve, request changes or reject.
- The bot contacts D&D Beyond only when a player explicitly asks for it. The interface is not official. The project owner approved its use for this private project; **a commercial project has to clarify it first.**
- XP never trigger a level-up or a message. The player chooses "Check level-up", starts it, changes the level on D&D Beyond themselves and finishes it. Only then are the XP charged, exactly once; the price is fixed at the start.
- For linked characters D&D Beyond must show the new level. The bot trusts the content of an uploaded file.
- XP corrections by moderators need a reason and appear in the history.

## Quests

Draft → publish → applications → choose players → start → complete.

- **Apply** offers only suitable characters and names the reason for the others. Personal boundaries are visible to the DM (and moderators) only and are deleted when the quest ends.
- When levels, limits or settings change, the bot checks open applications again and informs those affected privately. Running quests stay unchanged.
- **Deadline:** with too few applications in total, the quest is cancelled. Otherwise the bot reminds the DM to choose. **Start:** with too few selected players, it is cancelled.
- **Complete:** confirm duration and attendance, then the bot pays the XP exactly once. DM XP collect on the account; the administrator decides whether they can be given to own characters.
- Private messages blocked? Then the text waits in the main menu.

## Rules

Moderators write drafts and publish them explicitly. Old versions stay available. Players browse and search in the menu. If a forum is configured, the bot creates one post per rule and updates it; deleted posts are created again with the next change.

## Backup and move

All data is in `westmarch.redb` in the data directory. Stop the bot, then:

```bash
westmarch data export backup.jsonl
westmarch data import backup.jsonl   # only into an instance without data
```

The export is readable text (JSON Lines) with a checksum and contains personal information, so keep it protected. Token and modules are not included.
