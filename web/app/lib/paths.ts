/** Absolute path: "C:\", "C:\x", "\\server\share" or "/x". */
export const isAbsPath = (p: string) => /^([a-z]:[\\/]?$|[a-z]:[\\/]|\\\\|\/)/i.test(p)

/** Join a folder and a child name with the separator the folder already uses. */
export function joinPath(base: string, name: string) {
  if (!base || isAbsPath(name)) return name
  const sep = base.includes('\\') || /^[a-z]:$/i.test(base) ? '\\' : '/'
  return base.endsWith(sep) ? base + name : base + sep + name
}

/** Last segment of a path. */
export function baseName(p: string) {
  const parts = p.split(/[\\/]/).filter(Boolean)
  return parts[parts.length - 1] ?? p
}
