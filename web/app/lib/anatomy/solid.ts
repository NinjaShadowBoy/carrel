// MIT © 2026 Ryan. Anatomy Vue Solid. See THIRD_PARTY_NOTICES.md.
import { defineComponent, h, type PropType } from "vue";
import type { Tone, SolidPaths } from './iso'
export const Solid = defineComponent({
  name: "Solid",
  props: {
    paths: {
      type: Object as PropType<SolidPaths>,
      required: true,
    },
    tone: {
      type: String as PropType<Tone>,
      default: "hi",
    },
    crease: {
      type: String as PropType<Tone | "none">,
      default: "faint",
    },
    halo: {
      type: Boolean,
      default: false,
    },
    lit: {
      type: Boolean,
      default: false,
    },
    flat: {
      type: Boolean,
      default: false,
    },
  },
  setup(props, { slots }) {
    return () => {
      const { paths, tone, crease, halo, lit, flat } = props;
      return h(
        "g",
        {
          class: "iso-solid",
          "data-lit": lit ? "" : undefined,
          "data-seamless": paths.seamless ? "" : undefined,
        },
        [
          halo ? h("path", { class: "iso-halo", d: paths.fill }) : null,
          h("path", { class: "iso-fill", d: paths.fill }),
          ...(flat
            ? []
            : paths.shades.map((d, shade) =>
                d ? h("path", { key: shade, class: "iso-shade", "data-shade": shade, d }) : null,
              )),
          flat ? null : h("path", { class: "iso-top", d: paths.top }),
          crease === "none" || !paths.crease
            ? null
            : h("path", { class: "iso-line iso-crease", "data-tone": crease, d: paths.crease }),
          crease === "none" || !paths.bevel
            ? null
            : h("path", { class: "iso-line iso-bevel", "data-tone": crease, d: paths.bevel }),
          slots.inner?.(),
          h("path", { class: "iso-line iso-edge", "data-tone": tone, d: paths.outline }),
          slots.default?.(),
        ],
      );
    };
  },
});

