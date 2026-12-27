# Workflows: quests, character review, rules and campaigns

[Index](README.md) · [Deutsch](../de/workflows.md)

## Quests

1. DM creates listing: title/description, start date and time, timezone, expected duration, optional level range (subject to admin configuration), minimum/maximum players (DM does not count), application deadline, optional campaign and rewards. Buttons for homebrew rules and public content warnings; structured rule references.
2. Server-wide minimum is mandatory. A quest minimum below it or a maximum below the effective minimum is invalid; automatically reject publication and explain why. Keep all other choices as configurable as possible.
3. Bot posts to configured channel/forum; interactive buttons for applying/accepting and declining/withdrawing. Private selection from the user's own approved characters within the applicable enabled level limits; configurable multiple applications/waiting list. Portal offers the same workflow.
4. DM selects participants and associated characters manually or uses a configured automatic selection mode (e.g. first come); character changes require player consent. Selected/non-selected users receive private message with operator-configurable text/emoji. If DMs are blocked, private bot inbox/ephemeral retrieval; never public personal rejection.
5. Personal boundaries shared with permission are available only to responsible DMs; check before play, allow adaptation or withdrawal. Never automatically reject a player based on a safety disclosure.
6. At application deadline and again at start, count confirmed unique players. Effective minimum = maximum of server and quest minimum. No start below minimum; automatically cancel unless correctly rescheduled in advance. DM does not count. Update status and send private notices.
7. Optionally export confirmed participants to Foundry. After play, confirm actual attendance and individual/shared rewards. Book player rewards and separate DM rewards (XP, fully customizable account- or character-bound currencies, items and unlocks) in enabled modules transactionally and exactly once. DM XP and currencies granted as DM rewards belong to the account initially; see [Economy](economy.md). Correct by reversal; retain history.

### Mandatory quest application level limits

**Optional enforcement:** Administrators can independently enable or disable minimum- and maximum-level checks in quest module administration (Discord and the optional web portal share the same server-side settings). With both disabled, applications have no level restrictions. DMs can set each permitted limit per quest or leave it unset if allowed by the administrator. Disabled or unset limits are ignored; enabled, configured limits are mandatory and cannot be bypassed by DM selection. When both limits are active and configured, the minimum must not exceed the maximum.

- Each enabled, configured lower and upper limit is inclusive. An exact required level is represented by minimum = maximum. Use the selected character's confirmed total level, including multiclassing; XP alone does not affect eligibility.
- Characters below an enabled minimum or above an enabled maximum cannot apply. Discord and the web portal mark them unavailable for selection (with the reason); the shared server-side use case revalidates the limits on every application and character change. Reject invalid requests without reserving a participant or waiting-list slot. Direct API calls, multiple applications and DM selection cannot bypass the limits.
- Revalidate applications for quests that have not started after a confirmed level change or a change to the quest's level limits or admin enforcement settings, especially during player selection and immediately before the quest starts. Cancel ineligible applications with a reason, release their slots and notify affected players privately. A different eligible owned character may be submitted subject to the deadline and selection procedure; never swap characters automatically. Preserve the history of started and completed quests.
- Disabling a limit does not cancel applications because of that limit; previously cancelled applications are not automatically reinstated. Count only still-eligible confirmed players toward the effective minimum. This rule controls participation in the specific quest, not general character approval. Validate and persist consistently, including concurrent applications and level or quest edits.

Example states: draft, published, selection, confirmed, started, completed, cancelled, archived. Persist UTC timestamps and display in local time.

## XP system and player-initiated leveling

D&D Beyond uses milestone advancement; only the bot maintains server-specific XP per character. Operators can configure rewards as fixed XP per quest, time-based XP (e.g. per confirmed hour), or a combination. Difficulty tiers have configurable fixed values, bonuses or multipliers; preview and confirm before payout. Duration basis, rounding, accounting unit and optional individual rewards are configurable; confirmed actual duration is the proposed default. All XP entries are auditable and idempotent.

DM XP is collected separately in a character-independent balance on the DM account. An allowed allocation from this balance to an owned character is an audited action configurable by the operator; it does not initiate a level-up check.

Operators can enter XP costs for each level transition individually or calculate them with a configurable validated scaling formula. Provide a preview of the entire table, maximum level and versioned rules. Illustrative example: level 3 → 4 costs 14 XP, 4 → 5 costs 12 XP, 5 → 6 costs 25 XP. Unspent XP carries over when advancing; XP credits explicitly trigger no automatic eligibility check, automatic level-up or unsolicited notification.

### Character overview and advancement workflow

The interactive Discord panel (and optional web portal) shows name, confirmed level, approval status, classes, optional rank and character deaths, XP balance, next-level cost and progress bar (e.g. 14/25 XP), currencies, approved character data, inventory, proficiencies/languages and D&D Beyond link. Enabled modules and permissions determine visible actions. Distinct original design; the Schicksalsweber example serves only as functional reference.

1. Player opens their character and explicitly clicks “Check level-up” (or corresponding command/web action).
2. Only then does the bot check confirmed level, configured level cost, available XP and any level cap. If insufficient, show the missing amount; no booking.
3. If sufficient, the player explicitly confirms/initiates advancement; the bot records a pending entitlement and privately instructs them: “You must level up manually in D&D Beyond (milestone). The bot does not change your character sheet.” Checking alone never changes confirmed level.
4. After manual advancement the player initiates sheet synchronization/JSON reimport or a designated confirmation for non-imported characters. Successful reconciliation and any normal character review confirm the new level. Deduct required XP exactly once in the same transactional operation; pending requests and retries must not cause double booking. Excess XP carries over. Cancellation/conflict retains an auditable status without unauthorized advancement.
5. Enabled quest level restrictions use confirmed level, not mere XP eligibility. No unsolicited checks on credit, scheduler or background job.

Specify handling of active requests under changed threshold revisions before implementation.

## Personal boundaries

Voluntary account-/character-level boundaries: hard limit, soft limit, advance warning and individual notes. Players control sharing, edit/delete information and may withdraw. Quest content warnings are public. Personal disclosures are not public and are excluded from quest reports, exports, general logs and AI. Access controls: [Operations](operations.md).

## Character import and moderation review

Import D&D Beyond references and JSON data that users are authorized to provide to the internal model; retain source/version/IDs. The known internal Character Service (`https://character-service.dndbeyond.com/character/v5/character/{id}`) is not an officially supported public API. Automated access requires appropriate authorization; never bypass access controls. Decision of the project owner (2026-12-25): its use is fine for this private project; a commercial project would have to clarify it first. Characters are loaded only when the player asks for it, when a moderator approves one, and once before a session. [D&D Beyond Terms](https://www.dndbeyond.com/en/terms-conditions).

Import/reimport compares species, classes/subclasses, attributes/skills, HP, feats, spells, equipment, homebrew, sources and level prerequisites. D&D Beyond updates must not overwrite earned server XP, currencies or approved items; confirmed level is updated through the designated player-initiated reconciliation/review workflow.

Review report contains **all checked entries**, including permitted, blocked, unknown and reason/rule ID/version. Bot posts protected review entry or equivalent view. Admin/moderator decides: approve, approve exception, request revisions, reject. **Never automatically reject a character.** Record versioned decision and show changes from the last approved sheet.

## Foundry / Schicksalsweber-inspired transfer

Planned: after participants are confirmed, send the responsible DM (resend on request) a private direct message with one complete copyable text block in a versioned format. They paste the entire block into a single Foundry input form, confirm import, and Foundry handles processing. If the Discord message limit is exceeded, offer a single complete text file rather than fragments requiring manual combination. Include quest ID, quest name, unique export ID, confirmed Discord ID, character name, D&D Beyond character ID or approved character record. Authorized DMs only. Exclude personal boundaries, tokens and unnecessary data.

The known SW-Importer approach processes quest messages and supports Foundry accounts, ownership assignment, importing/updating characters and companions. Inspect actual parser and format before promising direct compatibility. The complete workflow requires a compatible existing Foundry import form or a minimal dedicated Foundry module with paste form. Foundry validates format, maps accounts/characters and ownership, and imports/updates authorized characters; provide preview, conflict handling and retry protection. Do not claim a compatible export already exists. D&D Beyond import only through authorized means.

## Rules, forum, website

One canonical versioned data source for public server rules, separate protected administrative rules. Link rule sets (2014/2024), permitted/blocked books and entries, homebrew, exceptions and structured validation. Publish drafts only on explicit approval; retain prior version and changelog. Interactive search, categories and previous/next navigation directly in Discord. Bot optionally creates/manages forum and posts; use stored IDs, update existing posts, reconstruct missing owned posts, retry failures internally. Server rulebook publicly available on optional portal without login. No full copying of unlicensed commercial rulebooks; own rules, appropriately licensed content or source references.

## Campaigns

Campaigns are server-wide story arcs, not fixed groups or DMs. Multiple active chapters/quest chains, shared timeline, world state, NPCs/factions and consequences; quests by different DMs/players influence one another. Document prerequisites/unlocks and check concurrent world-state changes. Distinguish public, participant-only, DM-only and private notes. Quest rewards may be linked to general progress or kept separate according to campaign settings.
