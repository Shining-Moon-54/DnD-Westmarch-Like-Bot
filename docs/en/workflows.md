# Workflows: quests, character review, rules and campaigns

[Index](README.md) · [Deutsch](../de/workflows.md)

## Quests

1. DM creates listing: title/description, start date and time, timezone, expected duration, level range, minimum/maximum players (DM does not count), application deadline, optional campaign and rewards. Buttons for homebrew rules and public content warnings; structured rule references.
2. Server-wide minimum is mandatory. A quest minimum below it or a maximum below the effective minimum is invalid; automatically reject publication and explain why. Keep all other choices as configurable as possible.
3. Bot posts to configured channel/forum; interactive buttons for applying/accepting and declining/withdrawing. Private selection from the user's own eligible characters; configurable multiple applications/waiting list. Portal offers the same workflow.
4. DM selects participants and associated characters manually or uses a configured automatic selection mode (e.g. first come); character changes require player consent. Selected/non-selected users receive private message with operator-configurable text/emoji. If DMs are blocked, private bot inbox/ephemeral retrieval; never public personal rejection.
5. Personal boundaries shared with permission are available only to responsible DMs; check before play, allow adaptation or withdrawal. Never automatically reject a player based on a safety disclosure.
6. At application deadline and again at start, count confirmed unique players. Effective minimum = maximum of server and quest minimum. No start below minimum; automatically cancel unless correctly rescheduled in advance. DM does not count. Update status and send private notices.
7. Optionally export confirmed participants to Foundry. After play, confirm actual attendance and individual/shared rewards. Book XP, gold and custom currencies/items in enabled modules transactionally and exactly once. Correct by reversal; retain history.

Example states: draft, published, selection, confirmed, started, completed, cancelled, archived. Persist UTC timestamps and display in local time.

## Personal boundaries

Voluntary account-/character-level boundaries: hard limit, soft limit, advance warning and individual notes. Players control sharing, edit/delete information and may withdraw. Quest content warnings are public. Personal disclosures are not public and are excluded from quest reports, exports, general logs and AI. Access controls: [Operations](operations.md).

## Character import and moderation review

Import D&D Beyond references and JSON data that users are authorized to provide to the internal model; retain source/version/IDs. The known internal Character Service (`https://character-service.dndbeyond.com/character/v5/character/{id}`) is not an officially supported public API. Automated access requires appropriate authorization; never bypass access controls. [D&D Beyond Terms](https://www.dndbeyond.com/en/terms-conditions).

Import/reimport compares species, classes/subclasses, attributes/skills, HP, feats, spells, equipment, homebrew, sources and level prerequisites. D&D Beyond updates must not overwrite earned server XP, approved level, currencies or approved items.

Review report contains **all checked entries**, including permitted, blocked, unknown and reason/rule ID/version. Bot posts protected review entry or equivalent view. Admin/moderator decides: approve, approve exception, request revisions, reject. **Never automatically reject a character.** Record versioned decision and show changes from the last approved sheet.

## Foundry / Schicksalsweber-inspired transfer

Planned: after participant selection offer versioned JSON export and copyable Discord text, segmented if necessary. Include quest ID, quest name, unique export ID, confirmed Discord ID, character name, D&D Beyond character ID or approved character record. Authorized DMs only. Exclude personal boundaries, tokens and unnecessary data.

The known SW-Importer approach processes quest messages and supports Foundry accounts, ownership assignment, importing/updating characters and companions. Inspect actual parser and format before promising direct compatibility. A dedicated Foundry importer is a possible later module. Do not claim a compatible export already exists. D&D Beyond import only through authorized means.

## Rules, forum, website

One canonical versioned data source for public server rules, separate protected administrative rules. Link rule sets (2014/2024), permitted/blocked books and entries, homebrew, exceptions and structured validation. Publish drafts only on explicit approval; retain prior version and changelog. Interactive search, categories and previous/next navigation directly in Discord. Bot optionally creates/manages forum and posts; use stored IDs, update existing posts, reconstruct missing owned posts, retry failures internally. Server rulebook publicly available on optional portal without login. No full copying of unlicensed commercial rulebooks; own rules, appropriately licensed content or source references.

## Campaigns

Campaigns are server-wide story arcs, not fixed groups or DMs. Multiple active chapters/quest chains, shared timeline, world state, NPCs/factions and consequences; quests by different DMs/players influence one another. Document prerequisites/unlocks and check concurrent world-state changes. Distinguish public, participant-only, DM-only and private notes. Quest rewards may be linked to general progress or kept separate according to campaign settings.
