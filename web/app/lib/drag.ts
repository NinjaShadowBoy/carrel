// Shared drag-and-drop payload for dragging course cards into the assistant composer.
export const CARREL_COURSE_MIME = 'application/x-carrel-course'

export interface CourseDragPayload {
  id: string
  label: string
  color?: string
}

export function writeCourseDrag(dt: DataTransfer | null, payload: CourseDragPayload): void {
  if (!dt) return
  dt.setData(CARREL_COURSE_MIME, JSON.stringify(payload))
  dt.setData('text/plain', `@${payload.label}`)
  dt.effectAllowed = 'copy'
}

export function hasCourseDrag(dt: DataTransfer | null | undefined): boolean {
  if (!dt) return false
  return Array.from(dt.types ?? []).includes(CARREL_COURSE_MIME)
}

export function readCourseDrag(dt: DataTransfer | null): CourseDragPayload | null {
  if (!dt) return null
  const raw = dt.getData(CARREL_COURSE_MIME)
  if (!raw) return null
  try {
    const parsed: unknown = JSON.parse(raw)
    if (!parsed || typeof parsed !== 'object') return null
    const rec = parsed as Record<string, unknown>
    if (typeof rec.id !== 'string' || !rec.id.trim()) return null
    return {
      id: rec.id,
      label: typeof rec.label === 'string' && rec.label.trim() ? rec.label.trim() : rec.id,
      color: typeof rec.color === 'string' ? rec.color : undefined,
    }
  } catch {
    return null
  }
}
