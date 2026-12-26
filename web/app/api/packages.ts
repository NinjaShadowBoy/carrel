import type { Course, ISO, Lang } from './types'

// ---------------------------------------------------------------- packages (.carrel)

export type PackageKind = 'course' | 'lesson' | 'exam'

/** Manifest of a `.carrel` file (docs/formats.md, "Manifest"). */
export interface Manifest {
  format: number
  kind: PackageKind
  carrel_version: string
  created: ISO
  course: {
    title: string
    short?: string
    languages: Lang[]
    primary_language: Lang
    mode: Course['mode']
    color?: string
    icon?: string
  }
  /** set for lesson packages */
  lesson?: string
  files: { path: string; sha256: string; size: number }[]
  /** the course PDFs, named but not included */
  pdfs: { path: string; sha256: string; pages: number }[]
}

export interface ImportTarget {
  /** send this as `target` */
  target: string
  /** target "new": the folder a new course gets */
  name?: string
  possible: boolean
  /** why not possible, or the new id of a renamed lesson */
  reason?: string
  /** lesson packages: the id it would get there */
  lesson?: string
}

/** POST /import/inspect */
export interface Inspected {
  manifest: Manifest
  targets: ImportTarget[]
}

/** POST /import and POST /imports/pending/import */
export interface ImportResult {
  course: string
  kind: PackageKind
  created: boolean
  lesson?: string
  renamed_from?: string
  module?: string
  module_added?: boolean
  added: { terms: number; concepts: number; topics: number }
  missing_pdfs: { path: string; sha256: string; pages: number }[]
  found_pdfs: { path: string; sha256: string; found_at: string }[]
  validation: { errors: string[]; warnings: string[] }
  /** pending imports: the renamed file, relative to the library */
  marked?: string
}

/** GET /imports/pending: a `.carrel` file found in the library folder. */
export interface PendingPackage {
  /** relative to the library root */
  path: string
  name: string
  size: number
  kind?: PackageKind
  title?: string
  lesson?: string
  created?: ISO
  carrel_version?: string
  /** set when the file is not a valid package */
  error?: string
}
