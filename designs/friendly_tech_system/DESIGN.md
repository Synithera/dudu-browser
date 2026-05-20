---
name: Friendly Tech System
colors:
  surface: '#f9f9f9'
  surface-dim: '#dadada'
  surface-bright: '#f9f9f9'
  surface-container-lowest: '#ffffff'
  surface-container-low: '#f3f3f3'
  surface-container: '#eeeeee'
  surface-container-high: '#e8e8e8'
  surface-container-highest: '#e2e2e2'
  on-surface: '#1a1c1c'
  on-surface-variant: '#414751'
  inverse-surface: '#2f3131'
  inverse-on-surface: '#f0f1f1'
  outline: '#717782'
  outline-variant: '#c1c7d2'
  surface-tint: '#0061a5'
  primary: '#005ea1'
  on-primary: '#ffffff'
  primary-container: '#2b78bf'
  on-primary-container: '#fdfcff'
  inverse-primary: '#a0caff'
  secondary: '#835500'
  on-secondary: '#ffffff'
  secondary-container: '#feae2c'
  on-secondary-container: '#6b4500'
  tertiary: '#5c5c5c'
  on-tertiary: '#ffffff'
  tertiary-container: '#757474'
  on-tertiary-container: '#fffcfb'
  error: '#ba1a1a'
  on-error: '#ffffff'
  error-container: '#ffdad6'
  on-error-container: '#93000a'
  primary-fixed: '#d2e4ff'
  primary-fixed-dim: '#a0caff'
  on-primary-fixed: '#001c37'
  on-primary-fixed-variant: '#00497e'
  secondary-fixed: '#ffddb4'
  secondary-fixed-dim: '#ffb955'
  on-secondary-fixed: '#291800'
  on-secondary-fixed-variant: '#633f00'
  tertiary-fixed: '#e4e2e1'
  tertiary-fixed-dim: '#c8c6c6'
  on-tertiary-fixed: '#1b1c1c'
  on-tertiary-fixed-variant: '#474747'
  background: '#f9f9f9'
  on-background: '#1a1c1c'
  surface-variant: '#e2e2e2'
typography:
  display-lg:
    fontFamily: Inter
    fontSize: 48px
    fontWeight: '700'
    lineHeight: 56px
    letterSpacing: -0.02em
  headline-lg:
    fontFamily: Inter
    fontSize: 32px
    fontWeight: '600'
    lineHeight: 40px
    letterSpacing: -0.01em
  headline-lg-mobile:
    fontFamily: Inter
    fontSize: 24px
    fontWeight: '600'
    lineHeight: 32px
  headline-md:
    fontFamily: Inter
    fontSize: 24px
    fontWeight: '600'
    lineHeight: 32px
  body-lg:
    fontFamily: Inter
    fontSize: 18px
    fontWeight: '400'
    lineHeight: 28px
  body-md:
    fontFamily: Inter
    fontSize: 16px
    fontWeight: '400'
    lineHeight: 24px
  label-md:
    fontFamily: Inter
    fontSize: 14px
    fontWeight: '500'
    lineHeight: 20px
  label-sm:
    fontFamily: Inter
    fontSize: 12px
    fontWeight: '600'
    lineHeight: 16px
    letterSpacing: 0.02em
rounded:
  sm: 0.25rem
  DEFAULT: 0.5rem
  md: 0.75rem
  lg: 1rem
  xl: 1.5rem
  full: 9999px
spacing:
  unit: 8px
  container-padding-mobile: 1.25rem
  container-padding-desktop: 2.5rem
  gutter: 1.5rem
  stack-sm: 0.5rem
  stack-md: 1rem
  stack-lg: 2rem
---

## Brand & Style
The design system is engineered to demystify complex privacy technology through an approachable, "human-first" interface. Targeted at non-technical users who value security without the friction of typical developer tools, the aesthetic draws inspiration from modern productivity software like Notion and Arc. 

The style is **Modern Minimalism** with a focus on high-quality whitespace and soft, tactile interactions. It prioritizes clarity over density, ensuring that users feel supported rather than overwhelmed. Every interaction should evoke a sense of calm, reliability, and effortless control.

## Colors
The palette centers on a soft blue primary to establish foundational trust. The background uses a slightly warm off-white (`#FAFAFA`) to reduce eye strain and provide a canvas where pure white (`#FFFFFF`) cards can subtly emerge. 

The accent orange is reserved strictly for primary calls to action and critical highlights to maintain visual hierarchy. Feedback colors are tuned to be legible but "soft"—avoiding aggressive neon tones in favor of a more harmonious, approachable system. Use low-opacity tints of these feedback colors for background containers and full-opacity for text and icons.

## Typography
The system utilizes **Inter** for all roles to leverage its exceptional legibility and systematic feel. Headlines use tighter letter spacing and heavier weights to feel "grounded." 

The body text starts at a generous 16px to ensure accessibility for all user groups. For complex browser settings or data tables, use `label-md`. Information density should be kept low; favor `body-lg` for onboarding and instructional content to maintain the approachable, friendly narrative.

## Layout & Spacing
This design system employs a **fixed grid** model for desktop dashboards to provide a stable, predictable environment for managing profiles. The desktop layout uses a 12-column grid with a maximum content width of 1280px.

Spacing follows a strict 8px linear scale. We prioritize "generous whitespace"—containers should never feel cramped. Use `stack-lg` (32px) for separating major sections and `stack-md` (16px) for grouping related elements within a card. Margins on mobile should be no less than 20px to prevent content from feeling pinched against the screen edges.

## Elevation & Depth
Depth is created through **Tonal Layers** supplemented by very soft, ambient shadows. There are three primary levels:

1.  **Base:** The `#FAFAFA` off-white background.
2.  **Surface:** Pure `#FFFFFF` cards and containers. These use a very subtle shadow (0px 4px 12px rgba(0,0,0,0.03)) to appear slightly lifted.
3.  **Overlay:** Modals and dropdowns. These use a more pronounced shadow (0px 12px 32px rgba(0,0,0,0.08)) to indicate temporary interaction and focus.

Avoid heavy borders or high-contrast dividers; use whitespace and subtle background shifts to define boundaries.

## Shapes
The shape language is consistently **Rounded**. The standard corner radius is 8px (`0.5rem`) for inputs and small buttons, while larger cards and surface containers use 16px (`1rem`). 

This softness is critical to the "approachable" brand promise, removing the visual "sharpness" often associated with technical or security software. Interaction states (like hover) should maintain these radii perfectly.

## Components
- **Buttons:** Use `rounded-lg` (8px). Primary buttons use the accent orange with white text for maximum visibility. Secondary buttons use a light blue tint background with primary blue text.
- **Cards:** White backgrounds, 16px radius, and a 1px soft gray border (#EEEEEE). Padding within cards should be a minimum of 24px.
- **Input Fields:** 12px vertical padding. Backgrounds should be white with a subtle 1px border. On focus, the border shifts to the primary blue with a 3px soft outer glow.
- **Chips/Badges:** Use a fully pill-shaped radius. These represent browser profile tags or status indicators. Use light background tints for secondary statuses.
- **Lists:** High row height (min 56px) with clear horizontal separators using `#F0F0F0`.
- **Icons:** Use Lucide-style icons with a 2px stroke width and rounded caps. Icons should be paired with text labels whenever possible to avoid technical ambiguity.
- **Browser Profiles:** Specialized cards that include a prominent profile icon, a "Quick Start" button in the accent color, and a simple status indicator.