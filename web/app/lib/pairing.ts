// The fragment belongs to Vue Router. A camera may instead put the
// query before the fragment. Capture both before boot can redirect on 401.
export function pairingCode(input: string): string {
  const match = /[?&]code=([^&#\s]+)/.exec(input)
  return match ? new URLSearchParams('code=' + match[1]).get('code')?.trim() ?? '' : ''
}

let initial = typeof location === 'undefined' ? '' : pairingCode(location.href)
export function takePairingCode() {
  const code = initial
  initial = ''
  return code
}
