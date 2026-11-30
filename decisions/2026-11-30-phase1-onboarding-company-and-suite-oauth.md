# Scoped company sales visibility, Admin › Company editor, You badge, and suite OAuth sign-in

Phase 1 of the Magnus Product Review implementation (`implementation_plan.md`).

## Choices and reasons

1. **Company sales figures default to owners and admins only (`SalesVisibility::Admins`).**
   - `decisions/2026-11-29-onboarding-gathers-context.md` flagged for the owner that sales figures kept into `/conventions/company/profile.md` entered every member's runs.
   - `Company` now carries `sales_visibility` (`admins` default, `everyone` opt-in), stored in `profile.md`'s frontmatter (with missing frontmatter on existing documents defaulting to `admins`, the safer privacy boundary per `AGENTS.md`).
   - `Kernel::company_for`, `Kernel::company_section`, `Kernel::bundle_read`, and `Kernel::bundle_search` all filter `Company::visible_to(administers)` so members never read admins-only sales figures through HTTP routes, system prompts, or bundle tools, and `Kernel::bundle_write` refuses direct run writes to `/conventions/company/profile.md`.
2. **Post-onboarding Company editor lives in Admin › Company (`OnbContext.mountCompany`).**
   - Rather than duplicating `COMPANY` fields or proposal rows, `OnbContext.mountCompany` mounts the same `companyBody()`, `save()`, and `click()` logic inside `ADMIN_SECTIONS` (`["company", "Company"]`), automatically inheriting the 5-minute password step-up gate on `PUT /v1/onboarding/company`.
3. **Cold-start Welcome vs Explore (`decisions/2026-11-21-ideas-go-to-explore`, `2026-11-29-onboarding-gathers-context`).**
   - Preserves the owner's rule that connecting non-mail/calendar apps from the Library leaves ideas in Explore without opening unsolicited threads, while ensuring a newcomer who connects any work app inside `#/start` and closes or finishes setup triggers `Welcome.start()`.
4. **Live `#/you` noticed-facts count badge.**
   - `App.noticedCount` tracks open `GET /v1/memory/noticed` items across `refresh()`, SSE `onboarding` domain updates, `you.js`, and `onboarding-context.js`, showing `.nav-you-count` on the `#/you` rail icon until all noticed items are kept or marked wrong.
5. **One-consent suite OAuth (`also` companion apps + shared-grant disconnect guard).**
   - `POST /v1/connectors/{name}/sign-in` accepts `also: Vec<String>` for brokered OAuth apps sharing the same provider registration and issuer, unions their scopes into one authorization URL, and fans out tokens on completion (`connector_sign_in_complete_apps` and `relay::handoff`), while `connect.js` records `Ev::Tools(Change::Consented)` for every app in the suite from one combined consent screen.
   - `Kernel::disconnect` checks `shares_grant` before calling the provider's revocation endpoint so disconnecting one app from a suite removes it locally without revoking sibling apps' shared refresh token until the last app disconnects.
