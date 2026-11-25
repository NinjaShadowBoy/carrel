// Phone photos are 3000-4000 px and 3-8 MB: far more than the grader needs
// to read handwriting, and slow to send over Wi-Fi or Tailscale. A scan is
// shrunk to MAX_SIDE on its long side as JPEG before upload.
const MAX_SIDE = 2400
const QUALITY = 0.85
// Below this size and MAX_SIDE, the original is sent as is.
const KEEP_BYTES = 1_500_000

/** A smaller JPEG of an image file, or the file itself when shrinking does
 * not help or the browser cannot decode it (PDF, HEIC on some browsers). */
export async function shrinkImage(file: File): Promise<File> {
  if (!file.type.startsWith('image/') || file.type === 'image/gif' || file.type === 'image/svg+xml') return file
  let bmp: ImageBitmap
  try {
    bmp = await createImageBitmap(file, { imageOrientation: 'from-image' })
  } catch {
    return file
  }
  try {
    const scale = Math.min(1, MAX_SIDE / Math.max(bmp.width, bmp.height))
    if (scale === 1 && file.size <= KEEP_BYTES) return file
    const w = Math.round(bmp.width * scale)
    const h = Math.round(bmp.height * scale)
    const canvas = document.createElement('canvas')
    canvas.width = w
    canvas.height = h
    const g = canvas.getContext('2d')
    if (!g) return file
    g.drawImage(bmp, 0, 0, w, h)
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/jpeg', QUALITY))
    if (!blob || blob.size >= file.size) return file
    return new File([blob], file.name.replace(/\.[^.]+$/, '') + '.jpg', { type: 'image/jpeg', lastModified: file.lastModified })
  } finally {
    bmp.close()
  }
}
