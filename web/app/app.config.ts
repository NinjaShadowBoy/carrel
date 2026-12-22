export default defineAppConfig({
  ui: {
    colors: {
      primary: 'blue',
      neutral: 'zinc',
    },
    select: {
      slots: {
        base: 'min-w-0 rounded-[8px] shadow-xs',
        value: 'truncate pointer-events-none',
        content: 'w-auto min-w-(--reka-select-trigger-width) max-w-[min(440px,calc(100vw-24px))] max-h-[min(22rem,var(--reka-select-content-available-height,22rem))] rounded-[14px] shadow-(--shadow-pop)',
        viewport: 'divide-y-0',
        group: 'p-1.5',
        label: 'px-2.5 py-1.5 text-xs font-semibold text-muted',
        item: 'relative rounded-[8px] before:rounded-[8px] items-center gap-2',
        itemLabel: 'whitespace-nowrap',
        itemTrailing: 'absolute start-2 top-1/2 -translate-y-1/2 ms-0',
      },
      variants: {
        size: {
          xs: { item: 'ps-6 pe-2.5 py-1.5 text-xs', itemTrailingIcon: 'size-3.5' },
          sm: { item: 'ps-7 pe-2.5 py-1.5 text-sm', itemTrailingIcon: 'size-4' },
          md: { item: 'ps-7 pe-3 py-1.5 text-sm', itemTrailingIcon: 'size-4' },
        },
      },
      defaultVariants: { color: 'neutral', variant: 'outline' },
    },
    selectMenu: {
      slots: {
        base: 'min-w-0 rounded-[8px] shadow-xs',
        value: 'truncate pointer-events-none',
        content: 'w-auto min-w-(--reka-combobox-trigger-width) max-w-[min(520px,calc(100vw-24px))] max-h-[min(24rem,var(--reka-combobox-content-available-height,24rem))] rounded-[14px] shadow-(--shadow-pop)',
        input: 'border-b border-default',
        viewport: 'scroll-py-1.5',
        group: 'p-1.5',
        label: 'px-2.5 py-1.5 text-xs font-semibold text-muted',
        item: 'relative rounded-[8px] before:rounded-[8px] items-center gap-2',
        itemLabel: 'whitespace-normal [overflow-wrap:anywhere]',
      },
      variants: {
        size: {
          xs: { item: 'px-2.5 py-1.5 text-xs' },
          sm: { item: 'px-2.5 py-1.5 text-sm' },
          md: { item: 'px-2.5 py-1.5 text-sm' },
        },
      },
      defaultVariants: { color: 'neutral', variant: 'outline' },
    },
    dropdownMenu: {
      slots: {
        content: 'min-w-44 max-w-[min(360px,calc(100vw-24px))] rounded-[14px] shadow-(--shadow-pop)',
        group: 'p-1.5',
        label: 'px-2.5 py-1.5 text-xs font-semibold text-muted',
        item: 'rounded-[8px] before:rounded-[8px] items-center gap-2',
      },
    },
    popover: {
      slots: {
        content: 'rounded-[14px] shadow-(--shadow-pop)',
      },
    },
    button: {
      slots: {
        base: 'rounded-[9px] font-medium transition-[background-color,box-shadow,color,translate] duration-150 ease-out motion-safe:enabled:active:translate-y-px pointer-coarse:min-h-11 pointer-coarse:min-w-11',
      },
      variants: {
        size: {
          xs: { base: 'rounded-[6px]' },
          sm: { base: 'rounded-[8px] text-[13px] leading-[18px]' },
        },
      },
      compoundVariants: [
        { color: 'primary', variant: 'solid', class: 'font-semibold text-(--primary-ink) hover:bg-primary active:bg-primary shadow-(--shadow-s) hover:shadow-(--shadow-m) active:shadow-none focus-visible:outline-primary focus-visible:outline-2 focus-visible:outline-offset-2' },
        { color: 'neutral', variant: 'outline', class: 'shadow-xs/5 bg-default hover:bg-elevated' },
      ],
      defaultVariants: { color: 'neutral', variant: 'outline', size: 'sm' },
    },
    input: {
      slots: { base: 'rounded-[8px] shadow-xs/5 transition-[box-shadow] focus-visible:ring-primary pointer-coarse:text-base pointer-coarse:min-h-11' },
      defaultVariants: { color: 'neutral', variant: 'outline', size: 'md' },
    },
    inputNumber: {
      slots: { base: 'pointer-coarse:text-base pointer-coarse:min-h-11' },
    },
    textarea: {
      slots: { base: 'rounded-[8px] shadow-xs/5 transition-[box-shadow] focus-visible:ring-primary pointer-coarse:text-base' },
      defaultVariants: { color: 'neutral', variant: 'outline', size: 'md' },
    },
    badge: {
      slots: { base: 'rounded-[4px] font-medium' },
      defaultVariants: { color: 'neutral', variant: 'soft', size: 'sm' },
    },
    tabs: {
      slots: {
        list: 'rounded-[9px] p-0.5 bg-muted',
        indicator: 'rounded-[7px] shadow-xs/5',
        trigger: 'rounded-[7px] font-medium text-muted hover:text-highlighted pointer-coarse:min-h-11 pointer-coarse:px-3',
      },
      compoundVariants: [
        { color: 'primary', variant: 'pill', class: { indicator: 'bg-default ring ring-default', trigger: 'data-[state=active]:text-highlighted' } },
        { color: 'neutral', variant: 'pill', class: { indicator: 'bg-default ring ring-default', trigger: 'data-[state=active]:text-highlighted' } },
      ],
    },
    checkbox: { slots: { base: 'rounded-[4px]' } },
    switch: {
      slots: {
        base: 'ring-1 ring-inset ring-(--rule-strong) data-[state=unchecked]:bg-(--surface-3) data-[state=checked]:bg-(--ok) dark:data-[state=checked]:bg-[color-mix(in_srgb,var(--ok)_68%,var(--bg))] data-[state=checked]:ring-transparent',
        thumb: 'bg-white shadow-xs data-[state=unchecked]:bg-white dark:data-[state=unchecked]:bg-[#d6d4ce]',
      },
    },
    radioGroup: { slots: { item: 'rounded-[10px]' } },
    modal: {
      slots: {
        overlay: 'bg-(--scrim) crl-scrim',
        content: 'rounded-[14px] shadow-(--shadow-pop) ring ring-default divide-y-0',
        header: 'pb-0',
        title: 'font-semibold text-lg tracking-tight text-highlighted',
        footer: 'justify-end gap-2',
      },
    },
    slideover: {
      slots: { overlay: 'bg-black/34 crl-scrim', content: 'shadow-xl/10 ring ring-default divide-y-0' },
    },
    toast: {
      slots: {
        root: 'rounded-[14px] shadow-(--shadow-pop) ring ring-default items-start p-3.5 max-h-[min(48vh,380px)]',
        wrapper: 'min-w-0 flex-1 flex flex-col',
        title: 'font-medium text-highlighted break-words [overflow-wrap:anywhere]',
        description: 'mt-1 text-sm text-muted max-h-[min(32vh,240px)] overflow-y-auto overscroll-contain pr-1.5 break-words [overflow-wrap:anywhere] whitespace-pre-wrap select-text',
        actions: 'mt-2.5 flex flex-wrap gap-1.5 shrink-0',
        close: 'shrink-0',
      },
    },
    table: {
      slots: {
        th: 'px-3 py-2 text-xs font-medium text-muted normal-case',
        td: 'px-3 py-2 text-sm text-default tabular-nums',
        base: 'border-separate border-spacing-0',
      },
    },
    alert: {
      slots: {
        root: 'rounded-[12px] gap-2 px-3.5 py-3 text-sm',
        icon: 'size-4 mt-0.5',
        title: 'font-medium',
        description: 'text-muted',
        actions: 'gap-1',
      },
      compoundVariants: [
        { color: 'neutral', variant: 'subtle', class: { root: 'bg-default ring-default text-default', icon: 'text-muted' } },
        { color: 'primary', variant: 'subtle', class: { root: 'bg-primary/4 ring-primary/32 text-default', icon: 'text-primary' } },
        { color: 'info', variant: 'subtle', class: { root: 'bg-info/4 ring-info/32 text-default', icon: 'text-info' } },
        { color: 'success', variant: 'subtle', class: { root: 'bg-success/4 ring-success/32 text-default', icon: 'text-success' } },
        { color: 'warning', variant: 'subtle', class: { root: 'bg-warning/4 ring-warning/32 text-default', icon: 'text-warning' } },
        { color: 'error', variant: 'subtle', class: { root: 'bg-error/4 ring-error/32 text-default', icon: 'text-error' } },
      ],
      defaultVariants: { color: 'neutral', variant: 'subtle' },
    },
    empty: {
      slots: {
        root: 'gap-6 px-6 py-12 md:py-16 text-balance',
        header: 'isolate gap-0',
        avatar:
          'relative mb-6 size-9 overflow-visible rounded-[8px] bg-default ring ring-default shadow-sm/5 text-highlighted ' +
          'before:absolute before:inset-0 before:-z-10 before:rounded-[8px] before:bg-default before:ring before:ring-default before:origin-bottom-left before:-translate-x-0.5 before:-rotate-10 before:scale-84 ' +
          'after:absolute after:inset-0 after:-z-10 after:rounded-[8px] after:bg-default after:ring after:ring-default after:origin-bottom-right after:translate-x-0.5 after:rotate-10 after:scale-84',
        title: 'font-semibold text-lg text-highlighted',
        description: 'mt-1 text-sm text-muted',
        body: 'gap-4 text-sm',
      },
      variants: { size: { md: { avatar: 'size-9 text-lg', title: 'text-lg', description: 'text-sm' } } },
      defaultVariants: { variant: 'naked', size: 'md' },
    },
    progress: {
      slots: { base: 'bg-accented', indicator: 'transition-transform duration-500' },
    },
  },
})
