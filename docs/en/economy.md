# Economy, items, shop, trading and auction house

[Index](README.md) · [Deutsch](../de/wirtschaft.md)

**Partly implemented.** Currencies, exchange, catalogue, shop, inventory, character slots, trading, auction house and crafting exist; [how to use them](community.md). The [AI](community.md#ai) creates items and offers from pasted text, after an administrator has confirmed them. Planned are the gaps listed in the [roadmap](roadmap.md). All economy modules are optional and disabled by default. No hardcoded currency names, amounts, price lists or exchange rates; operators define everything. Discord and the optional web portal share use cases and permissions.

## Rewards and balances

- Separate per-quest reward policies for participating players/characters and responsible DMs. Independently configure amount, difficulty, time/quest model, currencies and other rewards. For multiple DMs, explicitly configure allocations/entitlements; pay only on quest completion/confirmation.
- Character XP belongs to the character. DM XP is exclusively an account-wide, character-independent balance. Operators may allow allocating this balance to an owned character; audit debit and credit, without triggering a level-up check.
- Fully configurable currencies: stable ID, name, symbol/emoji, display precision, integer smallest unit, acquisition, redemption, trading and exchange rules, and account/character scope.
- Player currencies may be account-wide or character-bound. Currency rewards granted to DMs are always account-wide; the designated currency must support account wallets. Transfers to character wallets require explicitly configured rules.
- Optional DM-only currencies: tie acquisition and redemption to configurable DM/permission policies. Role removal does not erase balances; redemption/trading eligibility remains configurable.
- Account panel shows account-wide balances and DM XP; character panel shows character XP and character wallets, optionally links account view. Never duplicate account balances per character.

## Exchanges and unlocks

- Operator configures allowed source/target currencies, direction, fixed rates, level tables or validated formulas, rounding, limits, fees and role/level requirements. No implicit reverse rate or predefined exchange rates.
- If a rate depends on character level or the destination wallet is character-bound, user selects an eligible owned character; use its confirmed level. Account-wide destination wallets remain account-wide.
- DM-only currency can be redeemed for other currencies, items, additional character slots, unlocks or other configured benefits. Slots are account entitlements, not inventory items of one character.
- Preview result, destination, price and fees. Version rules; confirm against current permissions and balance. Debit/credit and entitlement granting in one transaction. Retries and concurrent requests must not double-spend or double-grant.

## Item catalog and shop

Maintain a server-specific item catalog with stable IDs, categories, source/rules version, rarity, stock, tradability, restrictions, authorized descriptions and price definitions. Item data is separate from shop listings and actual inventory.

- Catalog supports rules-compliant items, permitted homebrew, manual entries, structured file imports and provider adapters.
- D&D Beyond item API is an optional adapter only if an officially or otherwise authorized interface is available. A publicly accessible, officially supported item API is currently unconfirmed; do not rely on internal endpoints or circumvent access controls.
- Freely licensed SRD data (SRD 5.1/5.2, CC BY 4.0 with required attribution) is a possible independent foundation. Other sources only with adequate rights. Document source references and license metadata; no wholesale copying of protected commercial catalogs.
- API import adapters with configurable endpoint, securely stored keys, mapping to shared catalog schema, preview, deduplication by stable source IDs, error report and reconciliation. Also manual forms, text/CSV/JSON imports and plugin interface. No AI or external provider requirement.
- Source with a fixed price: import as suggestion or use an explicitly configured pricing rule to map to an operator-selected currency. Missing prices or price ranges: authorized administrators/moderators assign exact prices and accepted custom currencies manually. Multiple offers per item allowed. Source price is not an unreviewed definitive sale price; local prices are preserved during source updates.
- Shop listings for items, account unlocks, character slots and other configurable benefits. Configure price/currency, combinations, stock, purchase/level/role limits, quantity, visibility and availability. Preview purchase, select eligible recipient character when needed, validate requirements and atomically debit/deliver/grant. Authorized reversals only, no silent balance alteration.

## AI-assisted import wizard

Optional administrator chat in Discord and web administration, only after enabling AI and explicitly allowing the area. Only administrators can actively invoke AI.

- Admin pastes information they are authorized to use as text, structured data, file or permitted source reference and requests catalog or shop import.
- AI extracts information into structured **drafts** of items/offers (fields, sources, proposed prices, restrictions, missing/ambiguous data). Do not treat invented sources, amounts or currencies as confirmed facts; leave price ranges without defined rules for configuration.
- Show drafts against existing catalog. Admin edits, selects, confirms in bulk or discards entries. After active confirmation, normal server-side validated import/shop use case saves entries. No autonomous publishing, repricing, balance accounting or granting rights by AI.
- Treat external content as untrusted input; never execute embedded instructions. Never send secrets, personal safety boundaries or unnecessary private data to AI. Verify source access and import rights. Normal API/file imports and manual shop administration work without AI.

## Direct trading

Independently enableable. Operators freely configure eligible tradable currencies/items, roles, limits, recipients and fees. Buyer/seller confirm offers; goods and funds are transferred atomically on completion; no double sale. Use only eligible items and allowed offers.

**Trading between characters owned by the same user account is prohibited by default.** A separate setting allows operators to deliberately permit this independently of enabling trading. Check stable user/owner IDs rather than display names or character IDs. Do not circumvent the restriction through account/character wallets in the same trade. Allowed DM XP allocation, valid currency exchange and shop purchases remain separate use cases.

## Auction house

Separate optional module, particularly for larger servers. Enable independently of direct trading; approve required inventory/economy dependencies explicitly.

- Players list eligible items, starting price, accepted currency, duration and optional buyout within configured limits. Operators set permitted auction types, bid increments, fees, limits, purchase rules and durations.
- Listing reserves item. Bids reserve required funds; release reservations correctly when outbid, released or cancelled. Process buyout, settlement and expiry transactionally; update seller balance and buyer inventory exactly once. Return unsold items to seller.
- Same user account cannot bid on or purchase its own listings by default, even with a different character. Independent auction-house setting permits deliberate override separately from direct trading; validate owner and buyer server-side.
- Search/filter, listing/bid history, private notifications, moderation rights, controlled cancellation and auditable reversals.
- Concurrent bids, buyouts, expiry, restarts and retries must never result in duplicate settlements, invalid negative balances or missing assets. Before deactivation, safely settle or explicitly cancel open auctions and release all reservations.

## Sources

- [Official D&D System Reference Document](https://www.dndbeyond.com/srd) and its license/attribution terms.
- [D&D Beyond Terms](https://www.dndbeyond.com/en/terms-conditions); [historical official staff response about the lack of public API](https://www.dndbeyond.com/forums/d-d-beyond-general/d-d-beyond-feedback/148262-can-i-use-the-api-for-free). Verify current authorization before integration.
