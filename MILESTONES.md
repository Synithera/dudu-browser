# Design System Implementation Plan: Dudu Browser New UI

## Context

The existing Dudu Browser UI uses a dark-themed, compact sidebar navigation pattern with a table-based profile list. The new designs introduce a "Friendly Tech System" — a modern, light-themed Material Design 3 inspired interface with:
- Soft blue primary (#005ea1) + orange accent (#feae2c) color palette
- Fixed 256px sidebar with text labels
- Card-based profile grid instead of table
- Inter typography with specific scale
- Material Symbols icons
- Rounded shapes (8px small, 16px large)

This is a **LARGE** project with 10 screens to implement across 8 phases.

---

## Design System Specs (from `designs/friendly_tech_system/DESIGN.md`)

### Colors
- primary: #005ea1
- secondary-container: #feae2c (for CTAs)
- surface: #f9f9f9
- surface-container: #eeeeee
- surface-container-low: #f3f3f3
- surface-container-high: #e8e8e8
- on-surface: #1a1c1c
- on-surface-variant: #414751
- outline: #717782
- outline-variant: #c1c7d2

### Typography (Inter)
- display-lg: 48px/700 (welcome pages)
- headline-lg: 32px/600 (page titles)
- headline-md: 24px/600 (section headers)
- body-lg: 18px/400 (descriptions)
- body-md: 16px/400 (default text)
- label-md: 14px/500 (buttons, nav)
- label-sm: 12px/600 (badges, chips)

### Spacing
- container-padding-desktop: 2.5rem (40px)
- container-padding-mobile: 1.25rem (20px)
- gutter: 1.5rem (24px)
- stack-lg: 2rem (32px)
- stack-md: 1rem (16px)
- stack-sm: 0.5rem (8px)

### Border Radius
- sm: 4px (inputs)
- lg: 8px (buttons, cards)
- xl: 16px (large cards)
- full: pill shape

---

## Implementation Phases

### Phase 1: Foundation (Design System)
**Goal**: Set up the new color tokens and theme infrastructure

Files to modify:
- `src/lib/themes.ts` — Add new "Dudu Light" theme as primary theme
- `src/app/globals.css` — Update with new design system CSS variables
- `src/components/theme-provider.tsx` — Ensure theme supports light mode

### Phase 2: Layout Shell
**Goal**: Redesign the main layout with new sidebar and top nav

Files to modify:
- `src/components/rail-nav.tsx` — Replace vertical icon rail with 256px sidebar
- `src/components/home-header.tsx` — Redesign top bar
- `src/app/page.tsx` — Update layout structure

New sidebar pattern:
- Fixed 256px left sidebar
- Logo at top with "Dudu Browser" branding
- Nav items: Profiles, Proxies, Settings, Advanced
- Active state: blue text + right border indicator
- "Create Profile" button at bottom
- User account card at very bottom

### Phase 3: Dashboard
**Goal**: Replace table with card grid, implement empty state

Files to modify:
- `src/components/profile-data-table.tsx` → Redesign as profile grid
- Create `profile-card.tsx` component
- Create `empty-state.tsx` component

New profile card design:
- Icon badge (browser type indicator)
- Profile name
- Tags/badges (browser version, group)
- Status indicator (proxy active/error)
- "Run Profile" button (orange)
- Quick actions on hover

### Phase 4: Create Profile Wizard
**Goal**: Implement 3-step wizard flow

Files to modify:
- `src/components/create-profile-dialog.tsx` — Complete redesign

Step designs:
1. **Step 1 (Details)**: Profile name input + browser core selection cards
2. **Step 2 (Proxy)**: Proxy options (None/Manual/Provider) with conditional form
3. **Step 3 (Review)**: Summary card + Launch button

### Phase 5: Settings Page
**Goal**: Implement settings dialog redesign

Files to modify:
- `src/components/settings-dialog.tsx` — Redesign sections

Settings sections:
- General (language, dark mode)
- Defaults (search engine)
- Sync (cloud sync setup)
- Account (subscription management)

### Phase 6: Proxy Management
**Goal**: Implement proxy management dialog redesign

Files to modify:
- `src/components/proxy-management-dialog.tsx` — Redesign

Proxy cards with:
- Provider badge
- Location/Type info
- Status indicator
- Usage count
- Test connection button

### Phase 7: Profile Details
**Goal**: Implement profile detail view

Files to modify:
- `src/components/profile-info-dialog.tsx` — Redesign

Profile detail sections:
- Hero stats with avatar
- Proxy health graph
- Activity log
- Advanced fingerprints (collapsible)
- Groups sidebar
- Notes section

### Phase 8: Onboarding
**Goal**: Implement welcome/onboarding screen

Files to modify:
- Create `onboarding-page.tsx`
- Update routing logic

Onboarding features:
- Centered landing page
- Brand logo + illustration
- Welcome text
- "Get Started" CTA
- Trust indicators

---

## Critical Files Summary

| Phase | Files |
|-------|-------|
| 1 | `src/lib/themes.ts`, `src/app/globals.css`, `src/components/theme-provider.tsx` |
| 2 | `src/components/rail-nav.tsx`, `src/components/home-header.tsx`, `src/app/page.tsx` |
| 3 | `src/components/profile-data-table.tsx`, `profile-card.tsx`, `empty-state.tsx` |
| 4 | `src/components/create-profile-dialog.tsx` |
| 5 | `src/components/settings-dialog.tsx` |
| 6 | `src/components/proxy-management-dialog.tsx` |
| 7 | `src/components/profile-info-dialog.tsx` |
| 8 | `onboarding-page.tsx`, `src/app/page.tsx` |

---

## Reusable Components

| Component | Purpose |
|----------|---------|
| `profile-card.tsx` | Profile card in grid view |
| `empty-state.tsx` | Dashboard empty state with illustration + tips |
| `nav-item.tsx` | Sidebar navigation item |
| `wizard-step.tsx` | Step indicator for wizards |
| `option-card.tsx` | Selectable option cards |

---

## Verification Steps

1. Run `pnpm dev` and verify app loads
2. Check sidebar navigation renders correctly with text labels
3. Verify profile cards display in grid (not table)
4. Test create profile wizard flow (3 steps)
5. Verify settings page renders with all sections
6. Check proxy management page
7. Verify profile details view
8. Check onboarding screen for new users
9. Run `pnpm lint && pnpm test` to ensure no regressions

---

## Notes

- Execute one phase at a time
- Each phase should be tested before moving to next
- Translation keys need to be added for new UI elements (follow CLAUDE.md rules)