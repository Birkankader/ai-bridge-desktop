/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{js,ts,jsx,tsx}'],
  darkMode: 'class',
  theme: {
    // Custom `2xs` (320px) and `xs` (440px) breakpoints added below the default
    // `sm` (640px). Smaller-than-default breakpoints must redefine the full
    // `screens` map in order (not via `extend`), otherwise they would be emitted
    // after `sm`..`2xl` and break mobile-first cascade ordering.
    screens: {
      '2xs': '320px',
      xs: '440px',
      sm: '640px',
      md: '768px',
      lg: '1024px',
      xl: '1280px',
      '2xl': '1536px',
    },
    extend: {
      colors: {
        // Legacy (deprecated, remove after migration)
        'ide-bg': 'var(--ide-bg)',
        'ide-fg': 'var(--ide-fg)',
        'ide-border': 'var(--ide-border)',
        'ide-accent': 'var(--ide-accent)',
        'ide-error': 'var(--ide-error)',
        'ide-warning': 'var(--ide-warning)',
        'ide-success': 'var(--ide-success)',

        // Surface
        // Channelized tokens use `rgb(var(--x-rgb) / <alpha-value>)` so Tailwind
        // opacity modifiers (e.g. bg-surface-base/80) work. `selected` keeps
        // `var()` because it is IDE-injected and may not be a solid RGB color.
        surface: {
          base: 'rgb(var(--surface-base-rgb) / <alpha-value>)',
          raised: 'rgb(var(--surface-raised-rgb) / <alpha-value>)',
          overlay: 'rgb(var(--surface-overlay-rgb) / <alpha-value>)',
          sunken: 'rgb(var(--surface-sunken-rgb) / <alpha-value>)',
          hover: 'rgb(var(--surface-hover-rgb) / <alpha-value>)',
          pressed: 'rgb(var(--surface-pressed-rgb) / <alpha-value>)',
          selected: 'var(--surface-selected)',
          tooltip: 'rgb(var(--surface-tooltip-rgb) / <alpha-value>)',
        },

        // Text  (usage: text-text-primary, text-text-primary/80 ...)
        text: {
          primary: 'rgb(var(--text-primary-rgb) / <alpha-value>)',
          secondary: 'rgb(var(--text-secondary-rgb) / <alpha-value>)',
          tertiary: 'rgb(var(--text-tertiary-rgb) / <alpha-value>)',
          disabled: 'rgb(var(--text-disabled-rgb) / <alpha-value>)',
          inverse: 'rgb(var(--text-inverse-rgb) / <alpha-value>)',
          link: 'rgb(var(--text-link-rgb) / <alpha-value>)',
          'on-tooltip': 'rgb(var(--text-on-tooltip-rgb) / <alpha-value>)',
        },

        // Border (usage: border-border-default, border-border-focus)
        border: {
          subtle: 'rgb(var(--border-subtle-rgb) / <alpha-value>)',
          default: 'rgb(var(--border-default-rgb) / <alpha-value>)',
          strong: 'rgb(var(--border-strong-rgb) / <alpha-value>)',
          control: 'rgb(var(--border-control-rgb) / <alpha-value>)',
          focus: 'rgb(var(--border-focus-rgb) / <alpha-value>)',
          divider: 'rgb(var(--border-divider-rgb) / <alpha-value>)',
        },

        // Accent
        // `primary-subtle` stays `var()` because dark theme defines it as rgba.
        accent: {
          DEFAULT: 'rgb(var(--accent-primary-rgb) / <alpha-value>)',
          primary: 'rgb(var(--accent-primary-rgb) / <alpha-value>)',
          'primary-hover': 'rgb(var(--accent-primary-hover-rgb) / <alpha-value>)',
          'primary-pressed': 'rgb(var(--accent-primary-pressed-rgb) / <alpha-value>)',
          'primary-fg': 'rgb(var(--accent-primary-fg-rgb) / <alpha-value>)',
          'primary-subtle': 'var(--accent-primary-subtle)',
          claude: 'rgb(var(--accent-claude-rgb) / <alpha-value>)',
          'claude-hover': 'rgb(var(--accent-claude-hover-rgb) / <alpha-value>)',
        },

        // State (usage: bg-state-success-bg, text-state-success-fg)
        // Only the `-fg` tokens are channelized; `-bg`/`-border` stay `var()`
        // because the dark theme defines them as rgba (alpha already baked in).
        state: {
          'success-bg':     'var(--state-success-bg)',
          'success-fg':     'rgb(var(--state-success-fg-rgb) / <alpha-value>)',
          'success-border': 'var(--state-success-border)',
          'warning-bg':     'var(--state-warning-bg)',
          'warning-fg':     'rgb(var(--state-warning-fg-rgb) / <alpha-value>)',
          'warning-border': 'var(--state-warning-border)',
          'error-bg':       'var(--state-error-bg)',
          'error-fg':       'rgb(var(--state-error-fg-rgb) / <alpha-value>)',
          'error-border':   'var(--state-error-border)',
          'info-bg':        'var(--state-info-bg)',
          'info-fg':        'rgb(var(--state-info-fg-rgb) / <alpha-value>)',
          'info-border':    'var(--state-info-border)',
          'pending-bg':     'var(--state-pending-bg)',
          'pending-fg':     'rgb(var(--state-pending-fg-rgb) / <alpha-value>)',
          'pending-border': 'var(--state-pending-border)',
        },

        // Overlay (usage: bg-overlay-scrim)
        overlay: {
          scrim: 'var(--overlay-scrim)',
          dim: 'var(--overlay-dim)',
        },

        // Tool call rows (usage: text-tool-label-fg)
        tool: {
          'label-fg': 'var(--tool-label-fg)',
        },
      },
      // The conversation column (Claude Desktop-like layout, 5 Nov 2026): 880px
      // including the 16px gutters, centred. The transcript, the composer and the
      // banners share it so they line up. In px, like the rail's width: in rem it
      // would move with the user's font size.
      maxWidth: {
        column: '880px',
      },
      boxShadow: {
        'token-sm': 'var(--shadow-sm)',
        'token-md': 'var(--shadow-md)',
        'token-lg': 'var(--shadow-lg)',
      },
      ringColor: {
        focus: 'rgb(var(--border-focus-rgb) / <alpha-value>)',
      },
      // The type scale of src/index.css (--font-*). Font size only, as the
      // arbitrary `text-[…]` values these replaced: line height stays the
      // element's own.
      fontSize: {
        '3xs': 'var(--font-3xs)',
        '2xs': 'var(--font-2xs)',
        caption: 'var(--font-caption)',
        label: 'var(--font-label)',
        'body-sm': 'var(--font-body-sm)',
        body: 'var(--font-body)',
        title: 'var(--font-title)',
        heading: 'var(--font-heading)',
        'heading-lg': 'var(--font-heading-lg)',
        display: 'var(--font-display)',
        'display-lg': 'var(--font-display-lg)',
        // Tailwind's own names, still on hundreds of elements, are steps of the
        // scale too. Their defaults assume a 16px root: at the 13px root `xs`
        // was 9.75px, under the scale's smallest text step, with lines 13px
        // apart, and `sm` 11.4px, so a list in a panel read smaller and tighter
        // than the setting rows around it. Unlike the steps above they keep a
        // line height of their own, one and a half times the size.
        xs: ['var(--font-label)', { lineHeight: '1.5' }],
        sm: ['var(--font-body)', { lineHeight: '1.5' }],
        base: ['var(--font-body)', { lineHeight: '1.5' }],
        lg: ['var(--font-heading)', { lineHeight: '1.4' }],
        xl: ['var(--font-heading-lg)', { lineHeight: '1.4' }],
      },
      fontFamily: {
        'ide-ui': 'var(--ide-font-ui)',
        'ide-code': 'var(--ide-font-code)',
        // Claude's prose (Literata). Defined with the theme; the message
        // renderers adopt `font-prose` in R4b.
        prose: 'var(--ide-font-prose)',
        // Tailwind's own `font-sans` / `font-mono` resolve to the theme's
        // families too, so the utilities already in the components pick up
        // Instrument Sans and DM Mono instead of the platform defaults.
        sans: 'var(--ide-font-ui)',
        mono: 'var(--ide-font-code)',
      },
      animation: {
        'fade-in': 'fadeIn 0.2s ease-out',
        'scale-in': 'scaleIn 0.2s ease-out',
        'pulse-subtle': 'pulseSubtle 2s cubic-bezier(0.4, 0, 0.6, 1) infinite',
      },
      keyframes: {
        fadeIn: {
          '0%': { opacity: '0' },
          '100%': { opacity: '1' },
        },
        scaleIn: {
          '0%': { transform: 'scale(0.95)', opacity: '0' },
          '100%': { transform: 'scale(1)', opacity: '1' },
        },
        pulseSubtle: {
          '0%, 100%': { opacity: '1' },
          '50%': { opacity: '0.85' },
        },
        // Grows from nothing to a row's height, so the rows below it slide down
        // rather than jumping. The cap is generous enough for the tallest row;
        // once the animation ends the element falls back to its natural height.
        slotOpen: {
          '0%': { maxHeight: '0', opacity: '0' },
          '100%': { maxHeight: '8rem', opacity: '1' },
        },
      },
    }
  },
  plugins: []
};
