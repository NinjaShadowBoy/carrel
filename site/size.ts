/** A download size as the reader's language writes it: "22 MB", "22 Mo". */
export const size = (language: string, megabytes: number) =>
  new Intl.NumberFormat(language, { style: 'unit', unit: 'megabyte', unitDisplay: 'short' }).format(megabytes)
